use super::{Format, LineEnding, Manuscript, Options, reading, text::lines};
use std::sync::{Arc, atomic::AtomicBool};

const PRINT_STYLE: &str = r#"<style media="print">
body { font-family: "SimSun", "Microsoft YaHei", "Noto Serif CJK SC", serif; font-size: 12pt; }
h1, h2 { break-after: avoid; line-height: 1.4; }
.prose { orphans: 2; widows: 2; }
</style>"#;

pub(crate) fn render(
    window: &tauri::Window,
    book: &Manuscript<'_>,
    options: &Options,
    cancelled: &Arc<AtomicBool>,
    notify: impl Fn(&str),
) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        platform::render(window, print_html(book, options)?, cancelled, notify)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, book, options, cancelled);
        Err("当前平台不支持 PDF 导出。".into())
    }
}

fn print_html(book: &Manuscript<'_>, options: &Options) -> Result<String, String> {
    let mut html_options = options.clone();
    html_options.format = Format::Html;
    html_options.line_ending = LineEnding::Lf;
    let title = lines(book.title).join("\n");
    let chapter_titles: Vec<_> = book
        .chapters
        .iter()
        .map(|chapter| lines(chapter.title).join("\n"))
        .collect();
    let normalized = Manuscript {
        title: &title,
        chapters: book
            .chapters
            .iter()
            .zip(&chapter_titles)
            .map(|(chapter, title)| super::Section {
                title,
                text: chapter.text,
            })
            .collect(),
    };
    let html = String::from_utf8(reading::render(&normalized, &html_options)?)
        .map_err(|_| "无法读取 PDF 排版内容。".to_owned())?;
    // The reading format has an interactive table of contents. The print version
    // retains its manuscript and styles, with no extra pages or document links.
    let (head, body) = html
        .split_once("</head><body>")
        .ok_or_else(|| "无法读取 PDF 排版结构。".to_owned())?;
    let (_, manuscript) = body
        .split_once("<main>")
        .ok_or_else(|| "无法读取 PDF 正文。".to_owned())?;
    Ok(format!(
        "{head}{PRINT_STYLE}</head><body><main>{manuscript}"
    ))
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{
        sync::{
            atomic::Ordering,
            mpsc::{self, Receiver, RecvTimeoutError, Sender},
        },
        time::{Duration, Instant},
    };
    use tauri::{
        Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
        webview::{NewWindowResponse, PlatformWebview},
    };
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{ICoreWebView2_16, ICoreWebView2Environment6},
        PrintToPdfStreamCompletedHandler,
    };
    use windows::{Win32::System::Com::IStream, core::Interface};

    const TIMEOUT: Duration = Duration::from_secs(180);
    const CHECK_INTERVAL: Duration = Duration::from_millis(50);
    const CHUNK_BYTES: usize = 32 * 1024;
    const MAX_PDF_BYTES: usize = 256 * 1024 * 1024;

    struct HiddenView(WebviewWindow);

    impl Drop for HiddenView {
        fn drop(&mut self) {
            let _ = self.0.destroy();
        }
    }

    pub(super) fn render(
        window: &tauri::Window,
        html: String,
        cancelled: &Arc<AtomicBool>,
        notify: impl Fn(&str),
    ) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + TIMEOUT;
        check_pending(deadline, cancelled)?;
        let id = crate::ids::new_id()?;
        notify("正在准备本机 PDF 排版窗口");
        let (view_tx, view_rx) = mpsc::channel();
        let handle = window.app_handle().clone();
        let profile = handle.state::<crate::folder::FolderGuard>();
        profile.verify()?;
        let data_dir = profile.path().to_owned();
        // WebView2 initialization is synchronous in Tauri. Keep it on a
        // separate worker so cancellation and the export timeout still apply.
        // If the receiver exits, the rejected late result drops HiddenView.
        std::thread::Builder::new()
            .name("vss-pdf-view".into())
            .spawn(move || {
                let blank = tauri::Url::parse("about:blank").expect("valid static URL");
                let result = WebviewWindowBuilder::new(
                    &handle,
                    format!("pdf-export-{id}"),
                    WebviewUrl::External(blank),
                )
                .data_directory(data_dir)
                .visible(false)
                .focused(false)
                .focusable(false)
                .skip_taskbar(true)
                .incognito(true)
                .devtools(false)
                .disable_drag_drop_handler()
                .on_navigation(|url| url.as_str() == "about:blank")
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false)
                .build()
                .map(HiddenView)
                .map_err(|_| "无法启动独立 PDF 排版窗口。".to_owned());
                let _ = view_tx.send(result);
            })
            .map_err(|_| "无法启动 PDF 排版线程。".to_owned())?;
        let view = receive(&view_rx, deadline, cancelled)??;
        // The implicit initial about:blank can be ready before Tauri attaches
        // the window to its manager. Never depend on a one-shot load event.
        notify("正在检查 PDF 排版页面");
        let probe = "location.href === 'about:blank' && document.readyState === 'complete' && !!document.body";
        while !evaluate(&view.0, probe.into(), deadline, cancelled)? {
            std::thread::sleep(CHECK_INTERVAL);
        }
        notify("正在载入文稿并检查字体");
        stage_html(&view.0, &html, deadline, cancelled)?;
        drop(html);

        let (tx, rx) = mpsc::channel();
        notify("正在生成 A4 页面");
        let print_cancelled = Arc::clone(cancelled);
        view.0
            .with_webview(move |webview| {
                if start_print(&webview, tx.clone(), deadline, print_cancelled).is_err() {
                    let _ = tx.send(Err("当前 WebView2 无法从页面生成 PDF。".into()));
                }
            })
            .map_err(|_| "无法访问 PDF 排版页面。".to_owned())?;
        receive(&rx, deadline, cancelled)?
    }

    fn check_pending(deadline: Instant, cancelled: &AtomicBool) -> Result<(), String> {
        if cancelled.load(Ordering::Acquire) {
            return Err("导出已取消。".into());
        }
        if Instant::now() >= deadline {
            return Err("PDF 生成超时。".into());
        }
        Ok(())
    }

    fn receive<T>(
        rx: &Receiver<T>,
        deadline: Instant,
        cancelled: &AtomicBool,
    ) -> Result<T, String> {
        loop {
            check_pending(deadline, cancelled)?;
            match rx.recv_timeout(CHECK_INTERVAL) {
                Ok(value) => {
                    check_pending(deadline, cancelled)?;
                    return Ok(value);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("PDF 排版窗口已关闭。".into()),
            }
        }
    }

    fn evaluate(
        view: &WebviewWindow,
        script: String,
        deadline: Instant,
        cancelled: &AtomicBool,
    ) -> Result<bool, String> {
        check_pending(deadline, cancelled)?;
        let (tx, rx) = mpsc::channel();
        view.eval_with_callback(script, move |result| {
            let _ = tx.send(result);
        })
        .map_err(|_| "无法设置 PDF 排版页面。".to_owned())?;
        match receive(&rx, deadline, cancelled)?.as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err("PDF 排版页面未能处理内容。".into()),
        }
    }

    fn stage_html(
        view: &WebviewWindow,
        mut html: &str,
        deadline: Instant,
        cancelled: &AtomicBool,
    ) -> Result<(), String> {
        const INIT: &str = "globalThis.__vssPdfParts = []; true";
        const FINISH: &str = r#"(() => {
            const text = globalThis.__vssPdfParts.join("");
            delete globalThis.__vssPdfParts;
            const parsed = new DOMParser().parseFromString(text, "text/html");
            if (!parsed.body.querySelector("main")) return false;
            document.replaceChild(document.adoptNode(parsed.documentElement), document.documentElement);
            document.body.getBoundingClientRect();
            return true;
        })()"#;
        if !evaluate(view, INIT.into(), deadline, cancelled)? {
            return Err("无法准备 PDF 排版页面。".into());
        }

        // NavigateToString has a per-document limit. Evaluate escaped chunks on
        // about:blank so long manuscripts never require a file or network URL.
        while !html.is_empty() {
            let (chunk, remaining) = split_chunk(html);
            html = remaining;
            let json =
                serde_json::to_string(chunk).map_err(|_| "无法编码 PDF 排版内容。".to_owned())?;
            if !evaluate(
                view,
                format!("globalThis.__vssPdfParts.push({json}); true"),
                deadline,
                cancelled,
            )? {
                return Err("无法载入 PDF 排版内容。".into());
            }
        }
        if !evaluate(view, FINISH.into(), deadline, cancelled)? {
            return Err("无法完成 PDF 排版。".into());
        }
        while !evaluate(
            view,
            "document.fonts.status === 'loaded'".into(),
            deadline,
            cancelled,
        )? {
            std::thread::sleep(CHECK_INTERVAL);
        }
        Ok(())
    }

    fn split_chunk(html: &str) -> (&str, &str) {
        let mut end = html.len().min(CHUNK_BYTES);
        while !html.is_char_boundary(end) {
            end -= 1;
        }
        html.split_at(end)
    }

    fn start_print(
        webview: &PlatformWebview,
        tx: Sender<Result<Vec<u8>, String>>,
        deadline: Instant,
        cancelled: Arc<AtomicBool>,
    ) -> windows::core::Result<()> {
        // COM interfaces and the returned IStream are used only on the
        // WebView2 UI apartment. The export worker receives plain bytes.
        unsafe {
            let environment = webview.environment().cast::<ICoreWebView2Environment6>()?;
            let settings = environment.CreatePrintSettings()?;
            settings.SetPageWidth(210.0 / 25.4)?;
            settings.SetPageHeight(297.0 / 25.4)?;
            settings.SetMarginTop(20.0 / 25.4)?;
            settings.SetMarginBottom(20.0 / 25.4)?;
            settings.SetMarginLeft(20.0 / 25.4)?;
            settings.SetMarginRight(20.0 / 25.4)?;
            settings.SetShouldPrintHeaderAndFooter(false)?;
            let page = webview
                .controller()
                .CoreWebView2()?
                .cast::<ICoreWebView2_16>()?;
            page.PrintToPdfStream(
                &settings,
                &PrintToPdfStreamCompletedHandler::create(Box::new(move |status, stream| {
                    let result = match (status, stream) {
                        (Ok(()), Some(stream)) => read_stream(&stream, deadline, &cancelled),
                        _ => Err("WebView2 未生成 PDF 文件。".into()),
                    };
                    let _ = tx.send(result);
                    Ok(())
                })),
            )
        }
    }

    fn read_stream(
        stream: &IStream,
        deadline: Instant,
        cancelled: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        let mut output = Vec::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            check_pending(deadline, cancelled)?;
            let mut count = 0;
            // SAFETY: Read receives a writable buffer covering the requested
            // byte count and a valid out parameter, on its owning apartment.
            unsafe {
                stream.Read(
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    Some(&mut count),
                )
            }
            .ok()
            .map_err(|_| "读取 PDF 数据失败。".to_owned())?;
            let bytes = buffer
                .get(..count as usize)
                .ok_or_else(|| "PDF 数据流无效。".to_owned())?;
            if bytes.is_empty() {
                break;
            }
            if output.len() + bytes.len() > MAX_PDF_BYTES {
                return Err("导出的 PDF 超过 256 MiB。".into());
            }
            output.extend_from_slice(bytes);
        }
        let end = output.iter().rposition(|byte| !byte.is_ascii_whitespace());
        if !output.starts_with(b"%PDF-")
            || !end.is_some_and(|index| output[..=index].ends_with(b"%%EOF"))
        {
            return Err("生成的 PDF 数据不完整。".into());
        }
        Ok(output)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn chunks_split_only_on_utf8_boundaries() {
            let html = format!("{}𠮷<script>😀", "甲".repeat((CHUNK_BYTES - 1) / 3));
            let (first, last) = split_chunk(&html);
            assert!(first.len() <= CHUNK_BYTES);
            assert!(last.starts_with('𠮷'));
            assert_eq!([first, last].concat(), html);
        }

        #[test]
        fn wait_observes_cancellation_and_expired_deadline() {
            let (_tx, rx) = mpsc::channel::<()>();
            let action = AtomicBool::new(true);
            assert_eq!(
                receive(&rx, Instant::now() + TIMEOUT, &action).unwrap_err(),
                "导出已取消。"
            );
            assert_eq!(
                receive(&rx, Instant::now(), &AtomicBool::new(false)).unwrap_err(),
                "PDF 生成超时。"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Section, Separation};

    #[test]
    fn print_html_has_offline_styles_and_only_requested_chapters() {
        let book = Manuscript {
            title: "秘密作品",
            chapters: vec![
                Section {
                    title: "甲\r\n章",
                    text: "<script>😀</script>\r\n尾行",
                },
                Section {
                    title: "乙章",
                    text: "正文",
                },
            ],
        };
        let options = Options {
            format: Format::Html,
            split: false,
            include_work: false,
            include_chapter: true,
            separation: Separation::Page,
            indent: false,
            line_ending: LineEnding::Crlf,
            bom: false,
            file_stem: String::new(),
        };
        let html = print_html(&book, &options).unwrap();
        assert!(html.contains("default-src 'none'"));
        assert!(html.contains(PRINT_STYLE));
        assert!(html.contains(r#"<section id="chapter-2" class="chapter-page">"#));
        assert!(html.contains("甲&#10;章"));
        assert!(html.contains("&lt;script&gt;😀&lt;/script&gt;&#10;尾行"));
        assert!(!html.contains("秘密作品"));
        assert!(!html.contains("<nav"));
        assert!(!html.contains("<script>"));
    }
}
