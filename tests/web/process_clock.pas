program ProcessClock;

// A run whose clock the page moves starts no processes: they would have another clock.

uses Puy.Process, System.SysUtils;

begin
  try
    TCommand.CreateSelf.Arg('x').Spawn;
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
end.
