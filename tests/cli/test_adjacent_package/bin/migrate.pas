program Migrate;

// A program read as a unit by its test: its main block does not run

uses MyApp.Calc;

type
  TStep = record
    Name: string;
  end;

  TBox<T> = class
    Value: T;
    constructor Create(const V: T);
  end;

const
  StepCount = 3;

var
  Done: Integer = 1;

constructor TBox<T>.Create(const V: T);
begin
  Value := V;
end;

function NextStep(N: Integer): Integer;
begin
  Result := Twice(N) + Done;
end;

begin
  Done := 100;
  WriteLn('migrating');
end.
