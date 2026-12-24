// puy-test: variable-dump, skip-web
// The frames of a task that failed and those that waited for it both have their values, and so
// do the captured variables of an anonymous method.
program vars_tasks;

{$WARN unused-variable OFF}

uses
  System.SysUtils, Puy.Tasks;

function Work(N: Integer): Integer;
var
  Left: Integer;
begin
  Left := N - 3;
  Result := 10 div Left;
end;

procedure Start(Base: Integer);
var
  F: IFuture<Integer>;
  Title: string;
begin
  Title := 'first';
  F := TTask.Future<Integer>(
    function: Integer
    var
      Mine: Integer;
    begin
      Mine := Base + 1;
      Title := 'changed';
      Result := Work(Mine);
    end);
  WriteLn(F.Value);
end;

begin
  Start(2);
end.
