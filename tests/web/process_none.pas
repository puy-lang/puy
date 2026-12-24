program ProcessNone;

// Without the option `process`, a run is no process and starts none.

uses Puy.OS, Puy.Platform, Puy.Process, System.SysUtils;

begin
  WriteLn('process ', GetProcessId, ', can start: ', TCapabilities.Process, ', processors: ', GetProcessorCount);
  try
    TCommand.Create('x').Spawn;
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
  try
    TCommand.CreateSelf;
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
end.
