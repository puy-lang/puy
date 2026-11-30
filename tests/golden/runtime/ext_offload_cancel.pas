// puy-test: native-only, test-ext, clock=0
program ExtOffloadCancel;

// A deadline abandons the wait for the job and leaves the isolate able to finish normally.
uses System.SysUtils, Puy.Tasks, TestExt.Offload;

begin
  try
    TTask.WithTimeout(50,
      procedure
      begin
        WriteLn('unexpected answer: ', OffloadAnswer(300));
      end);
  except
    on E: ETimeoutError do
      WriteLn(E.ClassName);
  end;
  WriteLn('main ends');
end.
