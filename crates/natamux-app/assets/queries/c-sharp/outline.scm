; Natamux outline patterns for C#: Natamux's own file, in the capture names of
; text_view/outline.rs. The nodes are the grammar's (tree-sitter-c-sharp).
; @entry: the item. @title: shown, and part of the name. @word: shown only.

; Namespaces and types: the keyword, then the name.
[
  (namespace_declaration "namespace" @word name: (_) @title)
  (class_declaration "class" @word name: (_) @title)
  (struct_declaration "struct" @word name: (_) @title)
  (interface_declaration "interface" @word name: (_) @title)
  (enum_declaration "enum" @word name: (_) @title)
  (record_declaration "record" @word name: (_) @title)
] @entry

; Methods, constructors and properties: the name.
[
  (method_declaration name: (_) @title)
  (constructor_declaration name: (_) @title)
  (property_declaration name: (_) @title)
] @entry
