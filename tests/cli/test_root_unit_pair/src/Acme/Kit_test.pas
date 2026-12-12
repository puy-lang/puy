// The test paired with the root unit sees its implementation section (docs/spec/units.md 2.4.1).
unit Acme.Kit_test;

interface

implementation

uses Acme.Kit;

[Test]
procedure Scales;
begin
  Assert(Scale(3, 4) = 12);
  Assert(Twice(5) = 10);
end;

end.
