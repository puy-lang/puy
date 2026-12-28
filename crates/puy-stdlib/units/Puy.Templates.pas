unit Puy.Templates;

// Text templates with the syntax of Django's templates (docs/spec/stdlib/Puy.Templates/README.md):
// {{ values }} with filters, {% tags %}, inheritance and inclusion, HTML escaping by default.
// Written from the specification only, not from any other implementation. The values are read
// through System.Rtti, so any type can be passed.

interface

uses
  System.Generics.Collections,
  System.SysUtils;

{$I Puy.Templates/Errors.Interface.inc}
{$I Puy.Templates/Loaders.Interface.inc}
{$I Puy.Templates/TTemplateEngine.Interface.inc}

implementation

uses
  Puy.Markdown,
  Puy.Trace.Native,
  System.Generics.Defaults,
  System.JSON,
  System.Rtti;

{$I Puy.Templates/Errors.Implementation.inc}
{$I Puy.Templates/Loaders.Implementation.inc}
{$I Puy.Templates/Values.Implementation.inc}
{$I Puy.Templates/Filters.Implementation.inc}
{$I Puy.Templates/Nodes.Implementation.inc}
{$I Puy.Templates/Parser.Implementation.inc}
{$I Puy.Templates/TTemplateEngine.Implementation.inc}

end.
