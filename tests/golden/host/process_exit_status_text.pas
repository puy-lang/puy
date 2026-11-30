program ProcessExitStatusText;

// Exit status formatting works without a process capability and uses unsigned exit codes.
uses
  Puy.Process, Puy.Signals;

procedure Report(const Status: TExitStatus);
begin
  WriteLn(Status.ToString, ' ', Status.Success);
end;

begin
  var Status := Default(TExitStatus);
  WriteLn(Status.Kind, ' ', Status.Code, ' ', Status.Signal, ' ', Status.SignalNumber);
  Report(Status);
  Status.Code := 1;
  Report(Status);
  Status.Code := $7FFFFFFF;
  Report(Status);
  Status.Code := $80000000;
  Report(Status);
  Status.Code := $C000013A;
  Report(Status);
  Status := Default(TExitStatus);
  Status.Kind := TExitKind.Signaled;
  Status.Signal := TSignal.sigKill;
  Status.SignalNumber := 9;
  Report(Status);
  Status.Signal := TSignal.sigTerm;
  Status.SignalNumber := 15;
  Report(Status);
  Status.Signal := TSignal.sigOther;
  Status.SignalNumber := 34;
  Report(Status);
end.
