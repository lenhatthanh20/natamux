; Natamux outline patterns for Java: Natamux's own file, in the capture names of
; text_view/outline.rs. The nodes are the grammar's (tree-sitter-java).
; @entry: the item. @title: shown, and part of the name. @word: shown only.

; Types: the keyword, then the name.
[
  (class_declaration "class" @word name: (_) @title)
  (interface_declaration "interface" @word name: (_) @title)
  (enum_declaration "enum" @word name: (_) @title)
  (record_declaration "record" @word name: (_) @title)
] @entry

; Methods and constructors: the name.
[
  (method_declaration name: (_) @title)
  (constructor_declaration name: (_) @title)
] @entry
