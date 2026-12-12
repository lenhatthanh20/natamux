//! The types of a lookup and the text helpers every language shares (T-0443). Apart from
//! `lookup.rs` so the PHP rules can use them without an import cycle.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Any,
    Class,
    Function,
    Method,
    /// A call whose receiver is unknown: a function or a method.
    Callable,
    Const,
    Property,
    /// The path of an `include` or `require`.
    File,
}

impl Want {
    pub fn as_str(self) -> &'static str {
        match self {
            Want::Any => "any",
            Want::Class => "class",
            Want::Function => "function",
            Want::Method => "method",
            Want::Callable => "callable",
            Want::Const => "const",
            Want::Property => "property",
            Want::File => "file",
        }
    }

    pub fn parse(text: &str) -> Want {
        match text {
            "class" => Want::Class,
            "function" => Want::Function,
            "method" => Want::Method,
            "callable" => Want::Callable,
            "const" => Want::Const,
            "property" => Want::Property,
            "file" => Want::File,
            _ => Want::Any,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookup {
    /// For `Want::File`: the include path as written, without quotes. For `Want::Class`: the
    /// short name; `class` then holds the full name.
    pub name: String,
    pub want: Want,
    /// Full name, when the syntax names the class (`Foo::`, a typed `$x`, `new Foo`, `@var`).
    pub class: Option<String>,
    /// Full name of the enclosing class, for `$this->`, `self::` and `static::`.
    pub self_class: Option<String>,
    /// `$x = Foo::bar()` gives (Some("Foo"), "bar"); `$x = foo()` gives (None, "foo"): the
    /// daemon finds the declared return type. Also a direct receiver: `Foo::f()->m()`,
    /// `$this->f()->m()`, `f()->m()`.
    pub call: Option<(Option<String>, String)>,
    /// The receiver is a property (full class name, property name): `$this->repo->find()`.
    pub prop: Option<(String, String)>,
}

pub(crate) fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The word before `start`, past a `\`-joined prefix (`new \App\` gives `new`).
pub(crate) fn prev_word(text: &str, start: usize) -> &str {
    let bytes = text.as_bytes();
    let mut i = start.min(bytes.len());
    while i > 0 && bytes[i - 1] == b'\\' {
        i -= 1;
        while i > 0 && is_word(bytes[i - 1]) {
            i -= 1;
        }
    }
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let end = i;
    while i > 0 && is_word(bytes[i - 1]) {
        i -= 1;
    }
    text.get(i..end).unwrap_or("")
}

/// The text after `end`, without the spaces in front.
pub(crate) fn after(text: &str, end: usize) -> &str {
    text.get(end..).unwrap_or("").trim_start()
}
