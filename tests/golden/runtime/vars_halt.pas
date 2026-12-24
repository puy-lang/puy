// puy-test: variable-dump, skip-web
// An exception dropped by `Halt` is reported with values; an exception of an implicit check is
// raised before the variable being assigned changes. A handler around the `Halt` never sees either
// exception, nor the one of a destructor `Halt` runs.
program vars_halt;

{$WARN unused-variable OFF}

uses
  System.SysUtils;

{$WARN unused-value OFF}

procedure Overflow(N: Integer);
var
  Sum: Integer;
begin
  Sum := High(Integer) - 5;
  Sum := (Sum + 1) + N;
end;

type
  IThing = interface
  end;
  TNoisy = class(TInterfacedObject, IThing)
    destructor Destroy; override;
  end;

destructor TNoisy.Destroy;
var
  Zero: Integer;
begin
  Zero := 0;
  WriteLn(1 div Zero);
  inherited;
end;

procedure Stop(Code: Integer);
var
  Thing: IThing;
begin
  Thing := TNoisy.Create;
  try
    Halt(Code);
  finally
    Overflow(100);
  end;
end;

begin
  try
    Stop(3);
  except
    on E: Exception do
      WriteLn(E.Message);
  end;
end.
