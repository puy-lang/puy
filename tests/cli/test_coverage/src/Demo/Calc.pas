// Small routines the compiler would inline, each kind of statement, and code no test runs
unit Demo.Calc;

interface

type
  TCounter = class(TRefObject)
  private
    FCount: Integer;
  public
    function Limit: Integer;
    procedure Next;
    procedure Reset; virtual;
  end;

  TBox<T> = class(TRefObject)
  private
    FValue: T;
  public
    procedure Put(const X: T);
    function Get: T;
  end;

function Id(X: Integer): Integer;
function Sum(N: Integer): Integer;
function Name(N: Integer): string;
function Guard(Fail: Boolean): Integer;
function First<T>(const A: TArray<T>): T;
function Last<T>(const A: TArray<T>): T;
function Count<T>(const A: TArray<T>): Integer;
procedure NotCalled;
procedure Nothing;

var
  Started: Integer = 1;

implementation

uses
  System.SysUtils;

function TCounter.Limit: Integer;
begin
  Result := 42;
end;

procedure TCounter.Next;
begin
  Inc(FCount);
end;

procedure TCounter.Reset;
begin
  FCount := 0;
end;

procedure TBox<T>.Put(const X: T);
begin
  FValue := X;
end;

function TBox<T>.Get: T;
begin
  Result := FValue;
end;

function Id(X: Integer): Integer;
begin
  Result := X;
end;

function Sum(N: Integer): Integer;
begin
  Result := 0;
  for var I := 1 to N do
    Result := Result + I;
  for var C in 'ab' do
    Result := Result + Ord(C) div 97;
  while Result > 100 do
    Dec(Result);
  repeat
    Inc(Result);
  until Result mod 2 = 0;
end;

function Name(N: Integer): string;
begin
  case N of
    1: Result := 'one';
    2: Result := 'two';
  else
    Exit('many');
  end;
  if N = 1 then
    Result := Result + '!'
  else if N = 3 then
    Result := Result +
      '?'
  else
    Result := Result + '.';
end;

function Guard(Fail: Boolean): Integer;
begin
  Result := 0;
  try
    try
      if Fail then
        raise Exception.Create('no');
      Result := 1;
    finally
      Inc(Result);
    end;
  except
    on E: EConvertError do Result := -1;
    on E: Exception do
      Result := -2;
  end;
end;

function First<T>(const A: TArray<T>): T;
begin
  Result := A[0];
end;

function Last<T>(const A: TArray<T>): T;
begin
  Result := A[High(A)];
end;

// Only a unit no test uses instantiates it
function Count<T>(const A: TArray<T>): Integer;
begin
  Result := Length(A);
end;

procedure NotCalled;

  procedure Inner;
  begin
    WriteLn('inner');
  end;

begin
  Inner;
end;

procedure Nothing;
begin
end;

initialization
  Started := Started + 1;

finalization
  Started := 0;

end.
