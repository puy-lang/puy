// The paired test of the root unit uses a unit that is not under the prefix.
unit Acme.Kit_test;

interface

implementation

uses Acme.Kit, Acme.Kit_extra;

[Test]
procedure Scales;
begin
  Assert(Scale(3, 4) = 12 + Extra - 1);
end;

end.
