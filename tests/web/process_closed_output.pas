program ProcessClosedOutput;

// Nobody reads the stream of the standard output any more: a write fails in the program, and the
// one at the end of the run is reported.

uses Puy.Tasks, System.SysUtils;

begin
  Sleep(20);
  try
    WriteLn('lost');
    Flush(Output);
  except
    on E: EInOutError do
      WriteLn(ErrOutput, E.ClassName, ': ', E.Message);
  end;
  Write('lost too');
end.
