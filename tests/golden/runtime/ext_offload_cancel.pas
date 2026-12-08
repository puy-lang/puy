// puy-test: native-only, test-ext, clock=0
program ExtOffloadCancel;

// A deadline abandons the wait for the job and leaves the isolate able to finish normally.
// The job outlasts the runner's limit on a wait for work outside the isolate (one second of
// real time), after which the stopped clock moves on to the deadline.
uses System.SysUtils, Puy.Tasks, TestExt.Offload;

begin
  try
    TTask.WithTimeout(50,
      procedure
      begin
        WriteLn('unexpected answer: ', OffloadAnswer(3000));
      end);
  except
    on E: ETimeoutError do
      WriteLn(E.ClassName);
  end;
  WriteLn('main ends');
end.
