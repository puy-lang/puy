program ProcessUnavailable;

// A page that says why it starts no processes (`process.unavailable`; docs/spec/web.md 4.12).

uses
  Puy.OS,
  Puy.Platform,
  Puy.Process,
  System.SysUtils;

begin
  WriteLn(
    'process ',
    GetProcessId,
    ', can start: ',
    TCapabilities.Process,
    ', processors: ',
    GetProcessorCount
  );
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
