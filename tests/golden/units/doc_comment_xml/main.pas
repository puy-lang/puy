// The XML form of the documentation comments is W0048, and `puy fix` converts it to Markdown
// where there is one way to (docs/spec/doc-comments.md 7.3).
program Main;

uses Old;

begin
  WriteLn(Old.Half(4));
end.
