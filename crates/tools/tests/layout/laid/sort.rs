#![allow(dead_code)]
//! Doc.
use std::{fmt, io::{self, Read}};
#[derive(Debug, Clone)]
pub(crate) struct A<'a, T: 'a+?Sized, const N: usize> where T: fmt::Debug {
    pub x: &'a mut[T; N],
    y: Box<dyn Fn(&str) -> Result<(), io::Error>+'a>,
}
impl<'a> A<'a, u8, 3> {
    pub fn f(&self, c: char) -> Option<u32> {
        'outer: loop {
            match c {
                'a'..='z'|'\'' => break 'outer,
                b if b == '{' && !self.y => {
                    let v = &mut*self.x;
                }
                _ => return -1,
            }
        }
        let s = r#"a "quoted" {
   text"#;
        let t = x as u64<<3;
        let u = a.0.1..=b?;
        let f = |x|x + 1;
        let g = ||{};
        let h: fn(&'a *const T, &'a &&T) = k;
        macro_rules! m{($($a:expr),*)=>{$(f($a);)*}; }
        println!("{}", b"\"x");
        Some(0x1F_u32)
    }
}
