; yogolint: definitions in Java.
; The bundled tags.scm has only classes, interfaces and methods, so everything is written here.

; types
(class_declaration
    name: (identifier) @name) @definition.class
(interface_declaration
    name: (identifier) @name) @definition.interface
(enum_declaration
    name: (identifier) @name) @definition.type
(record_declaration
    name: (identifier) @name) @definition.type
(annotation_type_declaration
    name: (identifier) @name) @definition.type

; methods (constructors are named after the class)
(method_declaration
    name: (identifier) @name) @definition.method
; annotation elements are read like fields (`@Retry(count = 3)`)
(annotation_type_element_declaration
    name: (identifier) @name) @definition.field

; constants: enum constants and names written in UPPER_SNAKE_CASE (`static final int MAX_RETRY`)
(enum_constant
    name: (identifier) @name) @definition.constant
((variable_declarator
    name: (identifier) @name) @definition.constant
    (#match? @name "^_*[A-Z][A-Z0-9_]*$"))

; fields, local variables, record components and parameters
(variable_declarator
    name: (identifier) @name) @definition.variable
(formal_parameter
    name: (identifier) @name) @definition.parameter
(catch_formal_parameter
    name: (identifier) @name) @definition.parameter
(enhanced_for_statement
    name: (identifier) @name) @definition.variable
(resource
    name: (identifier) @name) @definition.variable
(lambda_expression
    parameters: (identifier) @name) @definition.parameter
(inferred_parameters
    (identifier) @name) @definition.parameter
(instanceof_expression
    name: (identifier) @name) @definition.variable
(record_pattern_component
    (identifier) @name) @definition.variable
