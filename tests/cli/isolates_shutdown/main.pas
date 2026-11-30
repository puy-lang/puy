program Main;

// When the main program ends (docs/spec/isolates.md 13): an isolate whose exception was never
// read warns of it when its future goes (W0032); the isolates still running, started by Run or
// Detached, are warned of (W0031) and canceled, and run their finally blocks and finalization;
// the main isolate's finalization runs once they all ended. The warnings name the isolates
// given a name (docs/spec/isolates.md 12.7). Only isolate 2 and the main isolate write, so that
// the output has one order.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates, Log;

function Named(const Name: string): TIsolateOptions;
begin
  Result := Default(TIsolateOptions);
  Result.Name := Name;
end;

var
  Failed, Running, Detached: ITask;
begin
  Failed := TIsolate.Run(
    procedure
    begin
      Report := True;
      raise EArgumentException.Create('never read');
    end, Named('parser'));
  while not Failed.IsDone do
    Sleep(1);
  Failed := nil;

  Running := TIsolate.Run(
    procedure
    begin
      Report := True;
      try
        Sleep(60000);
      finally
        WriteLn('isolate 2: finally');
      end;
    end);
  Detached := TIsolate.Detached(
    procedure
    begin
      Sleep(60000);
    end, Named('idle'));
  Report := True;
  Sleep(50);
  WriteLn('the main program ends');
end.
