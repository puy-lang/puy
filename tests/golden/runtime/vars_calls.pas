// puy-test: variable-dump, skip-web
// Routines small enough to be inlined have frames and values of their own; `var` arguments show
// the variable, field or element they were given, also where it is lent out of a container.
program vars_calls;

uses
  System.SysUtils;

type
  TPoint = record
    X, Y: Integer;
    procedure Check(Limit: Integer);
  end;
  TLine = record
    A, B: TPoint;
    Name: string;
  end;
  TLines = array[0..1] of TLine;
  TBox<T> = class
    Items: TArray<T>;
    function Get(Index: Integer): T;
  end;

procedure TPoint.Check(Limit: Integer);
begin
  if X > Limit then
    raise ERangeError.Create('too far');
end;

function TBox<T>.Get(Index: Integer): T;
begin
  Result := Items[Index];
end;

procedure Move(var P: TPoint; var Name: string; out Done: Boolean);
begin
  Inc(P.X, 100);
  Name := Name + '!';
  P.Check(50);
  Done := True;
end;

procedure Outer(N: Integer);
var
  Lines: TLines;
  Done: Boolean;
  Total: Integer;

  procedure Inner(K: Integer);
  begin
    Total := Total + K;
    Lines[1].Name := 'second';
    Move(Lines[1].B, Lines[1].Name, Done);
  end;

begin
  Total := N;
  Lines := Default(TLines);
  Inner(N * 2);
  WriteLn(Done);
end;

procedure Boxed;
var
  Ints: TBox<Integer>;
  Texts: TBox<string>;
begin
  Texts := TBox<string>.Create;
  Texts.Items := ['a'];
  WriteLn(Texts.Get(0));
  Ints := TBox<Integer>.Create;
  try
    try
      WriteLn(Ints.Get(4));
    finally
      Ints.Free;
      Texts.Free;
    end;
  finally
    Outer(5);
  end;
end;

begin
  Boxed;
end.
