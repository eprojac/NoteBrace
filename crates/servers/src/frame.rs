//! Messages as they stand in the stream: a header with the length, an empty line, the text.

use std::io::{BufRead, Read, Write};

/// The longest message that is read.
pub(crate) const LONGEST: usize = 32 << 20;
/// As much is passed over between messages: programs that start a server like to say hello there.
const RUBBISH: usize = 1 << 20;
const HEADER: &str = "content-length:";

#[derive(Debug, PartialEq)]
pub(crate) enum Broken {
    /// The stream ended.
    End,
    TooLong,
    Rubbish,
}

/// Reads the next message. What stands between two messages and is no header is passed over.
pub(crate) fn read(from: &mut impl BufRead) -> Result<Vec<u8>, Broken> {
    let (mut length, mut passed) = (None, 0);
    loop {
        let mut line = Vec::new();
        let count = from.by_ref().take(8 << 10).read_until(b'\n', &mut line).map_err(|_| Broken::End)?;
        if count == 0 {
            return Err(Broken::End);
        }
        passed += count;
        let line = String::from_utf8_lossy(&line).to_ascii_lowercase();
        if let Some((_, number)) = line.split_once(HEADER) {
            length = number.trim().parse::<usize>().ok();
        } else if line.trim_end_matches(['\r', '\n']).is_empty()
            && let Some(length) = length
        {
            return body(from, length);
        } else if passed > RUBBISH {
            return Err(Broken::Rubbish);
        }
    }
}

fn body(from: &mut impl BufRead, length: usize) -> Result<Vec<u8>, Broken> {
    if length > LONGEST {
        return Err(Broken::TooLong);
    }
    let mut body = Vec::new();
    match from.take(length as u64).read_to_end(&mut body) {
        Ok(count) if count == length => Ok(body),
        _ => Err(Broken::End),
    }
}

pub(crate) fn write(to: &mut impl Write, message: &[u8]) -> std::io::Result<()> {
    write!(to, "Content-Length: {}\r\n\r\n", message.len())?;
    to.write_all(message)?;
    to.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(stream: &[u8]) -> (Vec<String>, Broken) {
        let (mut stream, mut found) = (stream, Vec::new());
        loop {
            match read(&mut stream) {
                Ok(message) => found.push(String::from_utf8(message).unwrap()),
                Err(why) => return (found, why),
            }
        }
    }

    #[test]
    fn messages_come_out_as_they_went_in() {
        let mut stream = Vec::new();
        write(&mut stream, b"{}").unwrap();
        write(&mut stream, "\u{e9}\r\n\r\nx".as_bytes()).unwrap();
        assert_eq!(all(&stream), (vec!["{}".into(), "\u{e9}\r\n\r\nx".into()], Broken::End));
    }

    #[test]
    fn what_is_no_message_is_passed_over() {
        let stream =
            b"Hello\n\nrunning 1 test\nContent-Type: x\r\ncontent-length:2\r\n\r\n{}\nnoise\r\nloud noiseContent-Length: 1\r\nOther: 3\r\n\r\n1";
        assert_eq!(all(stream), (vec!["{}".into(), "1".into()], Broken::End));
        assert_eq!(all(&vec![b'x'; RUBBISH * 2]), (vec![], Broken::Rubbish));
        assert_eq!(all(b"Content-Length: many\r\n\r\n{}"), (vec![], Broken::End));
    }

    #[test]
    fn a_message_has_a_longest_length() {
        assert_eq!(all(format!("Content-Length: {}\r\n\r\n{{", LONGEST + 1).as_bytes()), (vec![], Broken::TooLong));
        // It ends in the middle of one.
        assert_eq!(all(b"Content-Length: 10\r\n\r\n{}"), (vec![], Broken::End));
    }
}
