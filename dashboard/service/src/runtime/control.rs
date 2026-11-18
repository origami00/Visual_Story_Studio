use std::io::{self, BufRead, Read};

#[derive(PartialEq, Eq)]
pub enum ControlCommand {
    Stop,
    Pair(String),
    Invalid,
}

/// Reads one complete private pipe frame. EOF or an oversized frame closes control.
pub fn read_control_command(reader: &mut impl BufRead) -> io::Result<Option<ControlCommand>> {
    Ok(read_control_frame(reader)?
        .as_deref()
        .map(parse_control_command))
}

pub(super) fn read_control_frame(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    const FRAME_LIMIT: u64 = b"pair 0123ABCD\r\n".len() as u64;
    let mut frame = Vec::with_capacity(FRAME_LIMIT as usize);
    reader.take(FRAME_LIMIT).read_until(b'\n', &mut frame)?;
    if frame.pop() != Some(b'\n') {
        return Ok(None);
    }
    if frame.last() == Some(&b'\r') {
        frame.pop();
    }
    Ok(Some(frame))
}

pub(super) fn parse_control_command(body: &[u8]) -> ControlCommand {
    match body {
        b"stop" => ControlCommand::Stop,
        _ => match body.strip_prefix(b"pair ") {
            Some(code)
                if code.len() == 8
                    && code
                        .iter()
                        .all(|byte| byte.is_ascii_digit() || (b'A'..=b'F').contains(byte)) =>
            {
                ControlCommand::Pair(String::from_utf8_lossy(code).into_owned())
            }
            _ => ControlCommand::Invalid,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_consecutive_control_frames_with_strict_canonical_codes() {
        let mut input = &b"pair ABCD0123\r\npair abcd0123\npair  ABCD0123\nstop\n"[..];
        let first = read_control_command(&mut input).unwrap();
        assert!(matches!(first, Some(ControlCommand::Pair(code)) if code == "ABCD0123"));
        assert!(matches!(
            read_control_command(&mut input).unwrap(),
            Some(ControlCommand::Invalid)
        ));
        assert!(matches!(
            read_control_command(&mut input).unwrap(),
            Some(ControlCommand::Invalid)
        ));
        assert!(matches!(
            read_control_command(&mut input).unwrap(),
            Some(ControlCommand::Stop)
        ));
        assert!(read_control_command(&mut input).unwrap().is_none());
    }

    #[test]
    fn incomplete_and_oversized_frames_end_control_without_approval() {
        for bytes in [&b"pair 01234567"[..], &b"pair 01234567890\nstop\n"[..]] {
            let mut input = bytes;
            assert!(read_control_command(&mut input).unwrap().is_none());
        }
    }
}
