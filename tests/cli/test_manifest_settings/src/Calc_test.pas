unit Calc_test;

interface

implementation

uses
  Puy.Runtime;

procedure Unused(A: Integer);
var
  X: Integer;
begin
end;

[Test]
procedure ReadsConfig;
var
  Found: Boolean;
begin
  Found := False;
  for var R in TRuntime.Snapshot.Settings do
    if R.Name = 'shutdown-grace' then
    begin
      Assert((R.Value = '250') and (R.Source = TRuntimeSettingSource.rsConfig));
      Found := True;
    end;
  Assert(Found);
end;

end.
