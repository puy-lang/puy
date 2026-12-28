program CompareLeftWritten;

// The left operand of a comparison is evaluated before the right one (semantics.md 3.1): a local
// variable there that the right one writes, as a `var` argument or in a nested routine, is
// compared with the value it had, in a condition, as a value and in an Assert, which records
// that value
uses
  System.SysUtils;

type
  TBig = set of 0..200;
  TProc = procedure of object;

  IThing = interface
  end;

  TThing = class(TInterfacedObject, IThing)
    destructor Destroy; override;
    procedure Run;
  end;

destructor TThing.Destroy;
begin
  WriteLn('destroyed');
  inherited;
end;

procedure TThing.Run;
begin
end;

function Put(var X: Integer; V: Integer): Integer;
begin
  X := V;
  Result := V;
end;

function PutText(var X: string; const V: string): string;
begin
  X := V + '!';
  Result := V;
end;

function PutBytes(var X: UTF8String; const V: UTF8String): UTF8String;
begin
  X := V + '!';
  Result := V;
end;

function PutSet(var X: TBig; const V: TBig): TBig;
begin
  X := V;
  Result := V;
end;

function PutThing(var X: IThing; const V: IThing): IThing;
begin
  X := V;
  Result := V;
end;

function PutProc(var X: TProc; V: TProc): TProc;
begin
  X := V;
  Result := V;
end;

procedure Numbers;
var
  N: Integer;
  Q: Boolean;

  function Nested: Integer;
  begin
    N := 6;
    Result := 6;
  end;

begin
  N := 1;
  Q := N < Put(N, 6);
  Write(Q);
  N := 1;
  if N < Put(N, 6) then
    Write(' then');
  N := 1;
  if N < Nested then
    Write(' then');
  N := 1;
  while N <> Put(N, 6) do
    Write(' body');
  // TryStrToInt writes without a call
  N := 1;
  if N = Ord(TryStrToInt('6', N)) then
    Write(' then');
  WriteLn(' ', N);
  N := 1;
  Assert(N < Nested);
  N := 1;
  try
    Assert(N > Nested);
  except
    on E: EAssertionFailed do
      for var V in E.Values do
        WriteLn(V.Expr, ' = ', V.Value);
  end;
end;

procedure Texts;
var
  S: string;
  B: UTF8String;
  Q: Boolean;

  function Nested: string;
  begin
    S := '';
    S := 'c' + IntToStr(2);
    Result := S;
  end;

begin
  S := 'a' + IntToStr(1);
  Q := S = PutText(S, 'a1');
  Write(Q, ' ', S);
  S := 'a' + IntToStr(1);
  if S = PutText(S, 'a1') then
    Write(' then');
  S := 'b' + IntToStr(1);
  if S < Nested then
    Write(' then');
  S := 'b' + IntToStr(1);
  Q := S = Nested;
  Write(' ', Q);
  B := UTF8String('b' + IntToStr(1));
  if B = PutBytes(B, 'b1') then
    Write(' then');
  WriteLn(' ', B);
end;

procedure Others;
var
  S: TBig;
  T, U: IThing;
  P: TProc;
  O: TThing;
  Q: Boolean;
begin
  S := [1, 100];
  Q := S = PutSet(S, [2, 100]);
  Write(Q);
  U := TThing.Create;
  T := TThing.Create;
  Q := T = PutThing(T, U);
  Write(' ', Q);
  if T = PutThing(T, nil) then
    Write(' then');
  O := TThing.Create;
  P := nil;
  Q := P = PutProc(P, O.Run);
  WriteLn(' ', Q);
end;

// The other types compared as numbers, and value parameters written by a nested routine
procedure Ordinals(N: Integer; S: string);
type
  TColor = (Red, Green);
var
  C: Char;
  B: Boolean;
  E: TColor;
  M: Currency;
  I: Int64;
  U: UInt64;

  function Letter: Char;
  begin
    C := 'z';
    Result := C;
  end;

  function Flag: Boolean;
  begin
    B := True;
    Result := B;
  end;

  function Color: TColor;
  begin
    E := TColor.Green;
    Result := E;
  end;

  function Money: Currency;
  begin
    M := 2.5;
    Result := M;
  end;

  function Long: Int64;
  begin
    I := 5000000000;
    Result := I;
  end;

  function Unsigned: UInt64;
  begin
    U := High(UInt64);
    Result := U;
  end;

  function Number: Integer;
  begin
    N := 9;
    Result := N;
  end;

  function Text: string;
  begin
    S := 'z' + IntToStr(N);
    Result := S;
  end;

begin
  C := 'a';
  if C < Letter then
    Write('Char ');
  B := False;
  if B <> Flag then
    Write('Boolean ');
  E := TColor.Red;
  if E < Color then
    Write('enumeration ');
  M := 1.5;
  if M < Money then
    Write('Currency ');
  I := 1;
  if I < Long then
    Write('Int64 ');
  U := 1;
  if U < Unsigned then
    Write('UInt64 ');
  if N < Number then
    Write('parameter ');
  if S < Text then
    Write('text');
  WriteLn;
end;

// The copy of the left operand is let go of when the statement ends: the instance ends at the
// assignment of nil, also when the nested routine only reads the variable
procedure Ends;
var
  T: IThing;

  function Current: IThing;
  begin
    Result := nil;
    if T = nil then
      WriteLn('wrong');
  end;

begin
  T := TThing.Create;
  if T = Current then
    WriteLn('wrong');
  WriteLn('before nil');
  T := nil;
  WriteLn('after nil');
end;

// An anonymous method writes the variable it captured, which is read through a cell
procedure Captured;
var
  S: string;
  N: Integer;
  Text: TFunc<string>;
  Number: TFunc<Integer>;
  Q: Boolean;
begin
  Text := function: string
    begin
      S := 'z';
      Result := 'c';
    end;
  Number := function: Integer
    begin
      N := 9;
      Result := 5;
    end;
  S := 'b';
  if S < Text() then
    Write('then ');
  S := 'b';
  Q := S < Text();
  Write(Q);
  N := 1;
  if N < Number() then
    Write(' then');
  WriteLn(' ', S, ' ', N);
end;

begin
  Numbers;
  Texts;
  Others;
  Ordinals(1, 'a');
  Captured;
  Ends;
end.
