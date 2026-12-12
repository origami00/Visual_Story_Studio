"""Independent standard-library export oracle. Run on synthetic smoke evidence only.

Usage: python -X utf8 -I -B tests/verify-export.py export-manifest.json
       python -X utf8 -I -B tests/verify-export.py --self-test
The oracle never imports application code or rewrites evidence.
"""
import hashlib
import html
from html.parser import HTMLParser
import io
import json
from pathlib import Path, PurePosixPath
import re
import stat
import sys
import unittest
import uuid
import zipfile
import xml.etree.ElementTree as ET


FORMATS = {'txt', 'markdown', 'docx', 'html', 'epub'}
W = '{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def prose(text, options):
    parts = re.split(r'(\r\n|\r|\n)', text)
    if options['indent']:
        for index in range(0, len(parts), 2):
            # Unicode White_Space (Python also treats U+001C..001F as space).
            if parts[index] and parts[index][0] not in '\u0009\u000a\u000b\u000c\u000d\u0020\u0085\u00a0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a\u2028\u2029\u202f\u205f\u3000':
                parts[index] = '\u3000\u3000' + parts[index]
    ending = options['lineEnding']
    if ending != 'original':
        for index in range(1, len(parts), 2):
            parts[index] = '\r\n' if ending == 'crlf' else '\n'
    return ''.join(parts)


def literal_title(title):
    return ''.join('&#%d;' % ord(c) if ord(c) < 128 and
                   (not c.isalnum()) else c for c in title)


def text_oracle(work, chapters, options):
    """Build expected bytes from source, separately from the Rust renderer."""
    markdown = options['format'] == 'markdown'
    nl = '\r\n' if options['lineEnding'] == 'crlf' else '\n'
    output = []
    if options['includeWork']:
        output.append(('# ' + literal_title(work) if markdown else work) + nl * 2)
    separator = {'none': nl, 'blank': nl * 2,
                 'rule': nl * 2 + '---' + nl * 2,
                 'page': nl * 2 + ('<!-- vss-page-break -->' if markdown else '\f') + nl * 2}[options['separation']]
    blocks = []
    for chapter in chapters:
        title = (('## ' + literal_title(chapter['title'])) if markdown else chapter['title']) + nl * 2 if options['includeChapter'] else ''
        body = prose(chapter['text'], options)
        if markdown:
            fence = '`' * max(3, 1 + max((len(m[0]) for m in re.finditer(r'`+', body)), default=0))
            body = fence + nl + body + nl + fence
        blocks.append(title + body)
    output.append(separator.join(blocks))
    return (b'\xef\xbb\xbf' if options['bom'] and not markdown else b'') + ''.join(output).encode('utf-8')


def xml(data):
    require(b'<!DOCTYPE' not in data.upper() and b'<!ENTITY' not in data.upper(), 'XML entity/DTD forbidden')
    return ET.fromstring(data)


def archive(data):
    z = zipfile.ZipFile(io.BytesIO(data))
    names = z.namelist()
    require(len(names) == len(set(names)), 'duplicate ZIP member')
    require(len(names) <= 1000 and sum(i.file_size for i in z.infolist()) <= 64 * 1024 * 1024, 'archive limit')
    for info in z.infolist():
        p = PurePosixPath(info.filename)
        require(not p.is_absolute() and '\\' not in info.filename and ':' not in info.filename and
                all(v not in ('', '.', '..') for v in info.filename.split('/')), 'unsafe ZIP member')
        require(not info.flag_bits & 1 and info.compress_type == zipfile.ZIP_STORED, 'unexpected ZIP compression/encryption')
        require(not stat.S_ISLNK(info.external_attr >> 16), 'ZIP symlink')
    require(z.testzip() is None, 'ZIP CRC mismatch')
    return z


class ReadingHTML(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.sections = []
        self.headings = []
        self.capture = None
        self.value = []
        self.ids = []
        self.prose_depth = 0

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        require(tag not in ('script', 'iframe', 'object', 'embed'), 'active HTML content')
        require(not any(k.startswith('on') for k in attrs), 'HTML event handler')
        if tag == 'section':
            self.ids.append(attrs.get('id'))
        if tag in ('h1', 'h2') or (tag == 'div' and 'prose' in attrs.get('class', '').split()):
            require(self.capture is None, 'nested prose/heading markup')
            self.capture = tag
            self.value = []
            self.prose_depth = 1
        elif self.capture:
            raise ValueError('prose must be literal text')

    def handle_endtag(self, tag):
        if self.capture == tag:
            text = ''.join(self.value)
            (self.sections if tag == 'div' else self.headings).append(text)
            self.capture = None

    def handle_data(self, data):
        if self.capture:
            self.value.append(data)


def reading_html(data, work, chapters, options):
    require(not data.startswith(b'\xef\xbb\xbf'), 'unexpected HTML BOM')
    p = ReadingHTML()
    p.feed(data.decode('utf-8', errors='strict'))
    p.close()
    require(p.capture is None, 'unclosed HTML content')
    require(p.ids == ['chapter-%d' % (i + 1) for i in range(len(chapters))], 'HTML chapter order/IDs')
    require(p.sections == [prose(c['text'], options) for c in chapters], 'HTML source text/whitespace mismatch')
    expected = ([work] if options['includeWork'] else []) + ([c['title'] for c in chapters] if options['includeChapter'] else [])
    require(p.headings == expected, 'HTML title sequence mismatch')


def verify_epub(data, work, chapters, options):
    z = archive(data)
    require(z.namelist()[0] == 'mimetype' and z.read('mimetype') == b'application/epub+zip', 'EPUB mimetype')
    require(z.infolist()[0].extra == b'', 'EPUB mimetype extra field')
    container = xml(z.read('META-INF/container.xml'))
    roots = container.findall('{urn:oasis:names:tc:opendocument:xmlns:container}rootfiles/{urn:oasis:names:tc:opendocument:xmlns:container}rootfile')
    require(len(roots) == 1 and roots[0].get('full-path') == 'EPUB/package.opf', 'EPUB rootfile')
    opf = xml(z.read('EPUB/package.opf'))
    ns = {'o': 'http://www.idpf.org/2007/opf'}
    items = opf.findall('o:manifest/o:item', ns)
    by_id = {item.get('id'): item for item in items}
    require(len(by_id) == len(items), 'EPUB duplicate manifest ID')
    refs = opf.findall('o:spine/o:itemref', ns)
    require(len(refs) == 1 and refs[0].get('idref') in by_id and by_id[refs[0].get('idref')].get('href') == 'text.xhtml', 'EPUB spine')
    require(any(item.get('properties') == 'nav' and item.get('href') == 'nav.xhtml' for item in items), 'EPUB navigation')
    for item in items:
        require('EPUB/' + item.get('href', '') in z.namelist(), 'EPUB missing manifest target')
    nav = xml(z.read('EPUB/nav.xhtml'))
    links = nav.findall('.//{http://www.w3.org/1999/xhtml}a')
    require([a.get('href') for a in links] == ['text.xhtml#chapter-%d' % (i + 1) for i in range(len(chapters))], 'EPUB navigation order')
    require([''.join(a.itertext()) for a in links] == [c['title'] if options['includeChapter'] else '第 %d 章' % (i + 1) for i, c in enumerate(chapters)], 'EPUB navigation titles')
    xml(z.read('EPUB/text.xhtml'))
    reading_html(z.read('EPUB/text.xhtml'), work, chapters, options)


def verify_docx(data, work, chapters, options):
    z = archive(data)
    required = {'[Content_Types].xml', '_rels/.rels', 'word/document.xml', 'word/styles.xml'}
    require(required <= set(z.namelist()), 'DOCX package missing parts')
    for name in z.namelist():
        if name.endswith(('.xml', '.rels')):
            root = xml(z.read(name))
            require(not any(e.get('TargetMode') == 'External' for e in root.iter()), 'DOCX external relationship')
    document = xml(z.read('word/document.xml'))
    body = document.find(W + 'body')
    require(body is not None, 'DOCX body missing')
    paragraphs = []
    rules = 0
    pages = 0
    actual_page_breaks, expected_page_breaks = [], []
    styles = xml(z.read('word/styles.xml'))
    east_asian = styles.find('.//' + W + 'docDefaults//' + W + 'rFonts')
    require(east_asian is not None and east_asian.get(W + 'eastAsia') == '宋体', 'DOCX body CJK font')
    for level in (1, 2):
        tag = next((style for style in styles.findall(W + 'style') if style.get(W + 'styleId') == 'Heading' + str(level)), None)
        require(tag is not None and tag.find('.//' + W + 'outlineLvl').get(W + 'val') == str(level-1), 'DOCX outline depth')
        require(tag.find('.//' + W + 'rFonts').get(W + 'eastAsia') == '黑体', 'DOCX heading CJK font')
    for p in body.findall(W + 'p'):
        rules += int(p.find(W + 'pPr/' + W + 'pBdr/' + W + 'bottom') is not None)
        if p.find(W + 'pPr/' + W + 'pageBreakBefore') is not None:
            pages += 1
            actual_page_breaks.append(len(paragraphs))
        text = []
        for e in p.iter():
            if e.tag == W + 't':
                require(e.get('{http://www.w3.org/XML/1998/namespace}space') == 'preserve', 'DOCX whitespace not preserved')
                text.append(e.text or '')
            elif e.tag == W + 'tab':
                text.append('\t')
            elif e.tag == W + 'br' and e.get(W + 'type') != 'page':
                text.append('\n')
        style = p.find(W + 'pPr/' + W + 'pStyle')
        paragraphs.append((style.get(W + 'val') if style is not None else '', ''.join(text)))
    expected = []
    if options['includeWork']:
        expected.append(('Heading1', re.sub(r'\r\n|\r', '\n', work)))
    for index, c in enumerate(chapters):
        if index:
            if options['separation'] == 'page':
                expected_page_breaks.append(len(expected))
            if options['separation'] == 'blank':
                expected.append(('', ''))
            elif options['separation'] == 'rule':
                expected.append(('', ''))
        if options['includeChapter']:
            expected.append(('Heading2' if options['includeWork'] else 'Heading1', re.sub(r'\r\n|\r', '\n', c['title'])))
        expected.extend(('', s) for s in re.split(r'\r\n|\r|\n', prose(c['text'], options)))
    require(actual_page_breaks == expected_page_breaks, 'DOCX break not on the first paragraph of its chapter')
    require(paragraphs == expected, 'DOCX paragraph/title/text sequence mismatch: %r != %r' % (paragraphs, expected))
    require(rules == (len(chapters) - 1 if options['separation'] == 'rule' else 0), 'DOCX separator rule count')
    require(pages == (len(chapters) - 1 if options['separation'] == 'page' else 0), 'DOCX pagination count')
    size = body.find(W + 'sectPr/' + W + 'pgSz')
    require(size is not None and size.get(W + 'w') == '11906' and size.get(W + 'h') == '16838', 'DOCX A4 dimensions')


def safe_file(root, relative):
    require(isinstance(relative, str) and '\\' not in relative and ':' not in relative, 'invalid output path')
    parts = relative.split('/')
    require(len(parts) >= 2 and parts[0] == '副本' and all(p not in ('', '.', '..') for p in parts), 'output outside synthetic 副本')
    path = root
    for part in parts:
        path = path / part
        s = path.lstat()
        require(not stat.S_ISLNK(s.st_mode) and not getattr(s, 'st_file_attributes', 0) & 0x400, 'redirected output path')
    require(stat.S_ISREG(s.st_mode) and s.st_nlink == 1, 'output not ordinary single-link file')
    require(s.st_size <= 64 * 1024 * 1024, 'output too large')
    return path


def verify(manifest_path, stage_only=False):
    raw = manifest_path.read_bytes()
    require(not raw.startswith(b'\xef\xbb\xbf'), 'manifest BOM forbidden')
    m = json.loads(raw.decode('utf-8', errors='strict'))
    require(m.get('schema') == 1 and str(uuid.UUID(m['exercise'])) == m['exercise'], 'manifest schema/exercise')
    root = manifest_path.parent
    results = json.loads((root / 'results.json').read_text(encoding='utf-8'))
    require(results.get('exercise') == m['exercise'] and results.get('mode') in ('export', 'export-scale'), 'UI exercise identity mismatch')
    if not stage_only:
        require(results.get('complete') is True, 'UI exercise incomplete')
    # The five-file-format milestone is independently sealed before the separate
    # print-to-PDF run. Never treat completion of that milestone as PDF success.
    five = json.loads((root / 'five-formats.json').read_text(encoding='utf-8'))
    require(five.get('complete') is True and five.get('exercise') == m['exercise']
            and five['exeSha256'] == results['exeSha256']
            and five['manifestSha256'] == digest(raw), 'incomplete, changed or mismatched five-format evidence')
    require(results.get('export', {}).get('complete') is True and
            results['export']['manifestSha256'] == digest(raw), 'missing UI manifest hash')
    require(any(item['label'] == 'reopened' for item in five['disk']) and
            all(item['sha256'] == five['databaseHash'] for item in five['disk']), 'database changed on restart')
    require({item['name'] for item in five['writes']} == {item['name'] for item in m['cases']},
            'write/manifest case mismatch')
    require(isinstance(m.get('work'), str) and isinstance(m.get('cases'), list) and m['cases'], 'manifest work/cases')
    report = {'schema': 1, 'exercise': m['exercise'], 'scope': 'five-formats', 'exeSha256': five['exeSha256'],
              'uiRunComplete': results.get('complete') is True, 'complete': False, 'cases': []}
    seen_paths, seen_names, formats = set(), set(), set()
    for case in m['cases']:
        result = {'name': case.get('name'), 'valid': False}
        report['cases'].append(result)
        try:
            require(isinstance(case['name'], str) and case['name'] and case['name'] not in seen_names, 'duplicate/empty case')
            seen_names.add(case['name'])
            o, chapters, files = case['options'], case['chapters'], case['files']
            require(o['format'] in FORMATS and o['lineEnding'] in ('original', 'lf', 'crlf') and o['separation'] in ('none', 'blank', 'rule', 'page'), 'unknown formatting option')
            for key in ('split', 'includeWork', 'includeChapter', 'indent', 'bom'):
                require(type(o[key]) is bool, 'option must be boolean: ' + key)
            require(not o['bom'] or o['format'] == 'txt', 'BOM only valid for TXT')
            formats.add(o['format'])
            require(chapters and all(isinstance(c['title'], str) and isinstance(c['text'], str) for c in chapters), 'invalid source chapters')
            require(len(files) == (len(chapters) if o['split'] else 1), 'split/combined file count')
            source = json.dumps(chapters, ensure_ascii=False, separators=(',', ':')).encode('utf-8')
            result['orderedSourceSha256'] = digest(source)
            result['chapters'] = [{'title': c['title'], 'utf8Sha256': digest(c['text'].encode('utf-8'))} for c in chapters]
            for index, f in enumerate(files):
                require(f['path'] not in seen_paths, 'duplicate output path')
                seen_paths.add(f['path'])
                data = safe_file(root, f['path']).read_bytes()
                require(type(f['bytes']) is int and f['bytes'] == len(data), 'byte count mismatch')
                require(re.fullmatch('[0-9a-f]{64}', f['sha256']) and digest(data) == f['sha256'], 'SHA256 mismatch')
                selected = [chapters[index]] if o['split'] else chapters
                fmt = o['format']
                if fmt in ('txt', 'markdown'):
                    data.decode('utf-8', errors='strict')
                    require(data == text_oracle(m['work'], selected, o), 'text bytes/title/order/Unicode/whitespace/BOM mismatch')
                elif fmt == 'html':
                    reading_html(data, m['work'], selected, o)
                elif fmt == 'docx':
                    verify_docx(data, m['work'], selected, o)
                else:
                    verify_epub(data, m['work'], selected, o)
            result['valid'] = True
        except (ValueError, KeyError, TypeError, OSError, ET.ParseError, zipfile.BadZipFile) as exc:
            result['error'] = str(exc)
    extra = set()
    for p in (root / '副本').rglob('*'):
        if not p.is_dir():
            extra.add(p.relative_to(root).as_posix())
    report['unlistedFiles'] = sorted(extra - seen_paths)
    report['missingFormats'] = sorted(FORMATS - formats)
    report['complete'] = all(c['valid'] for c in report['cases']) and not report['unlistedFiles'] and not report['missingFormats']
    return report


class OracleTests(unittest.TestCase):
    def options(self, **changes):
        return dict(format='txt', split=False, includeWork=False, includeChapter=False,
                    separation='none', indent=False, lineEnding='original', bom=False, **changes)

    def test_whitespace_unicode(self):
        text = '甲\r\n\r乙\n\t丙\n　丁\n😀e\u0301\n'
        self.assertEqual(prose(text, self.options()), text)
        o = self.options()
        o.update(indent=True, lineEnding='crlf')
        self.assertEqual(prose(text, o), '　　甲\r\n\r\n　　乙\r\n\t丙\r\n　丁\r\n　　😀e\u0301\r\n')

    def test_literal_fences_and_bom(self):
        o = self.options()
        o.update(format='markdown', includeWork=True)
        self.assertEqual(text_oracle('A *', [{'title': '', 'text': '```\n<&>'}], o), b'# A&#32;&#42;\n\n````\n```\n<&>\n````')
        o.update(format='txt', includeWork=False, bom=True)
        self.assertEqual(text_oracle('', [{'title': '', 'text': '\ufeff甲'}], o), b'\xef\xbb\xbf\xef\xbb\xbf' + '甲'.encode())

    def test_html_reparse(self):
        o = self.options()
        reading_html(b'<main><section id="chapter-1"><div class="prose">&lt;x&gt;&#13;&#10;\t&amp;</div></section></main>', '', [{'title': '', 'text': '<x>\r\n\t&'}], o)
        with self.assertRaises(ValueError):
            reading_html(b'<section id="chapter-1"><div class="prose"><b>x</b></div></section>', '', [{'title': '', 'text': 'x'}], o)

    def test_zip_rejects_duplicate_and_traversal(self):
        for names in [('ok', 'ok'), ('../escape',)]:
            data = io.BytesIO()
            import warnings
            with warnings.catch_warnings():
                warnings.simplefilter('ignore', UserWarning)
                with zipfile.ZipFile(data, 'w') as z:
                    for name in names:
                        z.writestr(name, b'x')
            with self.assertRaises(ValueError):
                archive(data.getvalue())

    def test_html_order_and_text_mutation(self):
        o = self.options()
        for document in (b'<section id="chapter-2"><div class="prose">x</div></section>',
                         b'<section id="chapter-1"><div class="prose">x </div></section>'):
            with self.assertRaises(ValueError):
                reading_html(document, '', [{'title': '', 'text': 'x'}], o)


if __name__ == '__main__':
    if sys.argv[1:] == ['--self-test']:
        unittest.main(argv=[sys.argv[0]])
    else:
        try:
            stage_only = len(sys.argv) == 3 and sys.argv[1] == '--five-only'
            require(len(sys.argv) == 2 or stage_only, 'usage: verify-export.py [--five-only] export-manifest.json')
            report = verify(Path(sys.argv[-1]).absolute(), stage_only)
        except Exception as error:
            report = {'schema': 1, 'complete': False, 'error': str(error)}
        print(json.dumps(report, ensure_ascii=False, indent=2))
        sys.exit(0 if report['complete'] else 1)
