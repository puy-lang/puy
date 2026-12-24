unit Spin_test;

interface

implementation

uses
  Spin, Puy.Isolates;

[Test]
procedure Waits;
begin
  Assert(TIsolate.Run<Integer>(Forever).Value = 1);
end;

end.
