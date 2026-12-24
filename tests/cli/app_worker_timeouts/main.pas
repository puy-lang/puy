// The time limit of a wait for Connection may end the task that accepts first, or the wait: no
// exception is left without a taker (a warning on standard error). The limit is reached at about
// the time the wait starts, a little earlier or later each time.
program Main;
uses
  Puy.Tasks,
  Puy.Workers,
  System.Diagnostics,
  System.SysUtils;
begin
  if TAppWorker.Role = 'late' then
  begin
    Sleep(60000);
    Exit;
  end;
  var Late := TAppWorker.Start('late');
  for var I := 0 to 200 do
  begin
    var Micros := 4600 + (I * 37) mod 500;
    try
      TTask.WithTimeout(
        5,
        procedure
        begin
          var W := TStopwatch.StartNew;
          while W.ElapsedTicks * 1000000 div TStopwatch.Frequency < Micros do
          begin
          end;
          var C := Late.Connection;
        end
      );
    except
      on E: ETimeoutError do
      begin
      end;
    end;
  end;
  Late.Terminate;
  WriteLn('done');
end.
