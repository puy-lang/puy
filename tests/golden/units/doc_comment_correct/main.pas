// Correct documentation comments give no warning (docs/spec/doc-comments.md 7).
program Main;

uses Store;

begin
  if ParamCount > 100 then
    Load('x');
  WriteLn('no warning');
end.
