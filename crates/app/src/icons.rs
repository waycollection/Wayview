//! Icons drawn for Wayview, in the text color they're given.

macro_rules! icon {
    ($name:ident, $body:literal) => {
        pub const $name: &[u8] = concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#000" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">"##,
            $body,
            "</svg>"
        )
        .as_bytes();
    };
}

icon!(PREVIOUS, r#"<path d="M11 3.6 5.6 9l5.4 5.4"/>"#);
icon!(NEXT, r#"<path d="M7 3.6 12.4 9 7 14.4"/>"#);
icon!(ROTATE, r#"<path d="M3 8a6 6 0 1 1 1.6 5.2M3 3.6V8h4.4"/>"#);
icon!(INFO, r#"<circle cx="9" cy="9" r="6.6"/><path d="M9 8.4v3.8M9 5.8v.1"/>"#);
icon!(TRASH, r#"<path d="M3 5h12M7 5V3.2h4V5M4.6 5l.7 10h7.4l.7-10"/>"#);
icon!(FOLDER, r#"<path d="M2.4 13.6V4.4h4.4L8.4 6h7.2v7.6z"/>"#);
icon!(COPY, r#"<rect x="6.4" y="6.4" width="8.4" height="8.4" rx="2"/><path d="M3.9 11.4a1.6 1.6 0 0 1-.7-1.3V5.2a2 2 0 0 1 2-2h4.9c.5 0 1 .3 1.3.7"/>"#);
icon!(DONE, r#"<path d="M4 9.6l3.4 3.2L14 5.6"/>"#);
icon!(MINUS, r#"<path d="M4 9h10"/>"#);
icon!(PLUS, r#"<path d="M4 9h10M9 4v10"/>"#);
