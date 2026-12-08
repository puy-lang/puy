program LoggingScopeHalt;

// Halt in a scope of TLog.WithFields (docs/spec/stdlib/Puy.Logging/README.md 4.3): Halt runs
// the finally blocks, so the scope ends there and is let go of before the finishing stage; the
// destructor of a value of its fields still logs with the default logger and reads a global
// variable, and nothing is left on the heap.

uses
  System.SysUtils, Puy.Logging;

type
  TResource = class(TRefObject)
  public
    destructor Destroy; override;
  end;

var
  Name: string;

destructor TResource.Destroy;
begin
  Log.Info('resource released', ['name', Name]);
  inherited;
end;

begin
  Name := 'db';
  TLog.WithFields(['resource', TResource.Create],
    procedure
    begin
      Log.Info('halting');
      Halt(0);
    end);
end.
