// A test's W0030 goes to `warnings` in the JSON report. In JUnit XML the warning
// stays between the test's own writes to standard error.
unit Tasks_test;

interface

implementation

uses
  System.SysUtils, Puy.Tasks, Puy.Testing;

[Test]
procedure LeavesAFailure;
begin
  WriteLn(ErrOutput, 'before the warning');
  var F := TTask.Future(procedure begin raise EInvalidOperation.Create('lost') end);
  while F.Status = TTaskStatus.Running do
    TTask.Yield;
  F := nil;
  WriteLn(ErrOutput, 'after the warning');
end;

[Test]
procedure ReadsTheFailure;
begin
  var F := TTask.Future(procedure begin raise EInvalidOperation.Create('read') end);
  AssertRaises<EInvalidOperation>(procedure begin F.Wait end);
end;

end.
