program DumpReadScope;

// Single- and multiple-target reads hold standard input across the whole statement.
var
  A, B: Integer;
begin
  Read(A, B);
  Read(A);
  WriteLn(A, ' ', B);
end.
