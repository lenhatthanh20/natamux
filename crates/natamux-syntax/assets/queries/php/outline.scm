; Natamux outline patterns for PHP: Natamux's own file, in the capture names of
; text_view/outline.rs. The nodes are the grammar's (tree-sitter-php).
; @entry: the item. @title: shown, and part of the name. @word: shown only.

; Namespaces and types: the keyword, then the name.
(namespace_definition "namespace" @word name: (_) @title) @entry
[
  (class_declaration "class" @word name: (_) @title)
  (interface_declaration "interface" @word name: (_) @title)
  (trait_declaration "trait" @word name: (_) @title)
  (enum_declaration "enum" @word name: (_) @title)
] @entry

; Functions, and methods with their visibility.
(function_definition "function" @word name: (_) @title) @entry
(method_declaration (visibility_modifier)? @word "function" @word name: (_) @title) @entry
