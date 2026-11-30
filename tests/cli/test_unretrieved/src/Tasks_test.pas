// Under `puy test`, the warning of an exception no one read from a task (W0030;
// docs/spec/tasks.md 10.2) goes to the standard error of the test it happened in.
unit Tasks_test;

interface

implementation

uses
  System.SysUtils, Puy.Tasks, Puy.Testing;

[Test]
procedure LeavesAFailure;
begin
  var F := TTask.Future(procedure begin raise EInvalidOperation.Create('lost') end);
  TTask.Yield;
end;

[Test]
procedure ReadsTheFailure;
begin
  var F := TTask.Future(procedure begin raise EInvalidOperation.Create('read') end);
  AssertRaises<EInvalidOperation>(procedure begin F.Wait end);
end;

end.
