unit release_test;

// The test of a script elsewhere in the package

interface

implementation

uses release;

[Test]
procedure TagsTheVersion;
begin
  Assert(Tag('2.1') = 'v2.1');
end;

end.
