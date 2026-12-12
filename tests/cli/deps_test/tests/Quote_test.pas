unit Quote_test;

// `puy test` compiles the test units with the dependencies of the package

interface

implementation

uses Acme.Json;

[Test]
procedure QuotesAndShouts;
begin
  Assert(Quote('hi') = '"hi!"');
end;

end.
