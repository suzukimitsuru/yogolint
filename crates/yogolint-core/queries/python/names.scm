; yogolint: definitions in Python.
; The bundled tags.scm of tree-sitter-python captures every module-level assignment as a constant
; (`logger = ...`), so it is not used and all definitions are listed here.
; Uses the same capture names as tags.scm (@name + @definition.<kind>).
; When two patterns capture the same name, the earlier pattern wins.

; properties are read like fields (`@property`, `@functools.cached_property`, `@total.setter`, pydantic's `@computed_field`)
(decorated_definition
    (decorator) @_decorator
    definition: (function_definition
        name: (identifier) @name)
    (#match? @_decorator "^@[ \t]*([A-Za-z_][A-Za-z0-9_.]*\\.)?(property|cached_property|setter|getter|deleter|computed_field)[ \t]*(\\(.*\\))?[ \t]*(#.*)?$")) @definition.field

; pytest fixtures are named after the value they provide (`def app():`), so they are read like variables
(decorated_definition
    (decorator) @_decorator
    definition: (function_definition
        name: (identifier) @name)
    (#match? @_decorator "^@[ \t]*(pytest\\.)?fixture([ \t(]|$)")) @definition.variable

; functions and methods
(function_definition
    name: (identifier) @name) @definition.function

; types
(class_definition
    name: (identifier) @name) @definition.class
(type_alias_statement
    left: (type (identifier) @name)) @definition.type

; constants: names written in UPPER_SNAKE_CASE (module constants, enum members)
((assignment
    left: (identifier) @name) @definition.constant
    (#match? @name "^_*[A-Z][A-Z0-9_]*$"))

; type aliases written in CapWords (`JsonValue = dict[str, Any]`, `OrderId = NewType("OrderId", int)`)
((assignment
    left: (identifier) @name) @definition.type
    (#match? @name "^_*[A-Z][A-Za-z0-9]*[a-z][A-Za-z0-9]*$"))

; variables, class attributes and instance attributes (`self.total = 0`)
(assignment
    left: (identifier) @name) @definition.variable
; unpacked targets of assignments, for loops and comprehensions (`key, value = pair`)
(pattern_list
    (identifier) @name) @definition.variable
(tuple_pattern
    (identifier) @name) @definition.variable
(list_pattern
    (identifier) @name) @definition.variable
((assignment
    left: (attribute
        object: (identifier) @_self
        attribute: (identifier) @name)) @definition.field
    (#eq? @_self "self"))
(for_statement
    left: (identifier) @name) @definition.variable
(for_in_clause
    left: (identifier) @name) @definition.variable
; `with open(path) as file`, `except ValueError as error`
(as_pattern_target
    (identifier) @name) @definition.variable
(named_expression
    name: (identifier) @name) @definition.variable

; parameters
(parameters
    (identifier) @name) @definition.parameter
(lambda_parameters
    (identifier) @name) @definition.parameter
(typed_parameter
    (identifier) @name) @definition.parameter
(default_parameter
    name: (identifier) @name) @definition.parameter
(typed_default_parameter
    name: (identifier) @name) @definition.parameter
(list_splat_pattern
    (identifier) @name) @definition.parameter
(dictionary_splat_pattern
    (identifier) @name) @definition.parameter
