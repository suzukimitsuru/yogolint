; yogolint: definitions that the bundled tags.scm of tree-sitter-typescript does not capture.
; The bundled tags.scm only adds TypeScript-specific signatures and interfaces to the JavaScript tags,
; so functions, classes, methods and values are all listed here.
; Uses the same capture names as tags.scm (@name + @definition.<kind>).
; When two patterns capture the same name, the earlier pattern wins.

; functions
(function_declaration
    name: (identifier) @name) @definition.function
(generator_function_declaration
    name: (identifier) @name) @definition.function
(variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression) (generator_function)]) @definition.function

; types
(class_declaration
    name: (type_identifier) @name) @definition.class
(type_alias_declaration
    name: (type_identifier) @name) @definition.type
(enum_declaration
    name: (identifier) @name) @definition.type

; class members. Getters and setters are read like fields
(method_definition
    ["get" "set"]
    name: [(property_identifier) (private_property_identifier)] @name) @definition.field
(method_definition
    name: [(property_identifier) (private_property_identifier)] @name) @definition.method
(public_field_definition
    name: [(property_identifier) (private_property_identifier)] @name) @definition.field
(property_signature
    name: (property_identifier) @name) @definition.field

; constants: enum members, and variables written in UPPER_SNAKE_CASE
(enum_body
    name: (property_identifier) @name) @definition.constant
(enum_assignment
    name: (property_identifier) @name) @definition.constant
((variable_declarator
    name: (identifier) @name) @definition.constant
    (#match? @name "^[A-Z][A-Z0-9_]*$"))

; variables. Names taken from an object (`const { id } = order`) are decided by the object, so only
; renamed ones are captured
(variable_declarator
    name: (identifier) @name) @definition.variable
(variable_declarator
    name: (array_pattern (identifier) @name)) @definition.variable
(variable_declarator
    name: (object_pattern (pair_pattern value: (identifier) @name))) @definition.variable
(for_in_statement
    left: (identifier) @name) @definition.variable
(catch_clause
    parameter: (identifier) @name) @definition.variable

; parameters
(required_parameter
    pattern: (identifier) @name) @definition.parameter
(optional_parameter
    pattern: (identifier) @name) @definition.parameter
(required_parameter
    pattern: (rest_pattern (identifier) @name)) @definition.parameter
(arrow_function
    parameter: (identifier) @name) @definition.parameter
