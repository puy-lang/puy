program ForInCtor;

// `for..in` over an array constructor (types.md chapter 5): an array, so the elements come in the
// order written and repeat. Its element type is the loop variable's type (a declared variable or
// `for var X: T`), or the type of the first element as `var X := E1` gives.

type
  TColor = (Red, Green, Blue);
  TInts = array of Integer;
  TPair = array[0..1] of Integer;
  TDigits = set of 0..9;
  TProc = reference to procedure;
  TProc<T> = reference to procedure(X: T);
  TDog = class
    Name: string;
    constructor Create(const AName: string);
  end;

constructor TDog.Create(const AName: string);
begin
  Name := AName;
end;

var
  Calls: Integer;
  G: Integer;

function Next: Integer;
begin
  Inc(Calls);
  Write('<', Calls, '>');
  Result := Calls;
end;

procedure SayA;
begin
  Write('A ');
end;

procedure SayB;
begin
  Write('B ');
end;

function Get: TProc;
begin
  Result := SayB;
end;

procedure Declared;
var
  C: Char;
  I: Integer;
  S: string;
  D: Double;
begin
  for C in ['c', 'a', 'b', 'a'] do
    Write(C, ' ');
  for I in [3, 1, 3, -2, 70000] do
    Write(I, ' ');
  // Each element is converted to the variable's type
  for S in ['b', 'aa', 'b'] do
    Write(S, ' ');
  for D in [1, 2.5] do
    Write(D:0:1, ' ');
  // An empty one runs no iteration
  for I in [] do
    Write('never');
  WriteLn;
end;

procedure Generic<T>(const A, B: T; Show: TProc<T>);
begin
  for var X in [B, A, B] do
    Show(X);
  for var X: T in [A] do
    Show(X);
end;

begin
  Declared;

  // The type of the first element
  for var X in ['c', 'a', 'c'] do
    Write(X, ' ');
  for var X in ['foo', 'b', 'foo'] do
    Write(X, ' ');
  for var X in (([3, 1, 3])) do
    Write(X, ' ');
  for var X in [TColor.Blue, TColor.Red] do
    Write(Ord(X), ' ');
  for var X in [TDog.Create('Pochi'), nil, TDog.Create('Shiro')] do
    if X <> nil then
    begin
      Write(X.Name, ' ');
      X.Free;
    end;
  WriteLn;

  // A written type; it is also what an inner constructor and an anonymous method take
  for var X: Int64 in [1, 5000000000] do
    Write(X, ' ');
  for var X: TInts in [[1, 2], [], [3]] do
    Write(Length(X), ' ');
  for var X: TPair in [[1, 2], [4, 3]] do
    Write(X[0] - X[1], ' ');
  for var X: TDigits in [[1..3, 5], []] do
    Write(2 in X, ' ');
  for var P: TProc in [procedure begin Write('one ') end, procedure begin Write('two ') end] do
    P();
  WriteLn;

  // Procedural elements: once the type is known a name is the routine itself, not a call
  var Say: TProc := SayA;
  for var P in [Get(), Say, SayB] do
    P();
  for var P: TProc in [SayB, SayA] do
    P();
  WriteLn;

  // Evaluated once, before the first iteration
  for var X in [Next, Next, Next] do
    Write(X, ' ');
  WriteLn;

  // Each iteration has its own variable
  var Procs: array of TProc := [];
  for var X in [30, 10, 20] do
    Procs := Procs + [procedure begin Write(X, ' ') end];
  for var P in Procs do
    P();
  WriteLn;

  // A global loop variable, Break and Continue
  for G in [4, 2, 3, 1] do
  begin
    if G = 2 then
      Continue;
    if G = 1 then
      Break;
    Write(G, ' ');
  end;
  WriteLn(G);

  Generic<string>('a', 'b', procedure(S: string) begin Write(S, ' ') end);
  WriteLn;
end.
