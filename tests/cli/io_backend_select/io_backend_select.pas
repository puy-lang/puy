program IOBackendSelect;

// The select backend reports its name and wakes tasks at their Sleep deadlines.
uses
  System.SysUtils, Puy.Platform, Puy.Tasks, Puy.Isolates;

begin
  WriteLn(TCapabilities.IOBackend);
  // A rendezvous orders the turns even if the process is descheduled between waits.
  var Turn := TChannel<Integer>.Create;
  var First := TTask.Future(
    procedure
    begin
      Sleep(10);
      WriteLn('first woke');
      Turn.Send(1);
      Turn.Receive;
      Sleep(10);
      WriteLn('first woke again');
    end);
  var Second := TTask.Future(
    procedure
    begin
      Turn.Receive;
      Sleep(10);
      WriteLn('second woke');
      Turn.Send(1);
    end);
  First.Wait;
  Second.Wait;
end.
