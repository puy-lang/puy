program SetInConstant;

{$R-}

// `in` with a constant set (types.md 8.3): a set of few ranges is tested with comparisons, one of
// more with the set itself (bytecode.md 2.12), and both give the same. Tested as a value and as a
// condition, at both ends of every range and just outside them, with the empty set, one element,
// sets around the limit of 8 ranges, and with values out of the range of the element type.

type
  TOp = (A, B, C, D, E, F, G, H);
  TDigit = 0..9;

const
  Eight = [1..2, 5, 9..10, 13, 17..18, 21, 25..26, 29];
  Nine = [1..2, 5, 9..10, 13, 17..18, 21, 25..26, 29, 33..34];
  Typed: set of TDigit = [0, 3..5, 9];
  Wide = [#0, 'a'..'z', 'あ', #$D800..#$DFFF, #$FFFF];

var
  Calls: Integer;

// The same answer from the value, the condition, and their negations
function Mark(Value, Cond, Negated: Boolean): string;
begin
  if (Value <> Cond) or (Value = Negated) then
    Exit('?');
  if Value then
    Result := 'x'
  else
    Result := '.';
end;

function IfEight(X: Integer): Boolean;
begin
  if X in Eight then Result := True else Result := False;
end;

function IfNine(X: Integer): Boolean;
begin
  if X in Nine then Result := True else Result := False;
end;

function IfTyped(X: Integer): Boolean;
begin
  if X in Typed then Result := True else Result := False;
end;

function IfOp(X: TOp): Boolean;
begin
  if X in [TOp.B..TOp.D, TOp.H] then Result := True else Result := False;
end;

function IfWide(X: Char): Boolean;
begin
  if X in Wide then Result := True else Result := False;
end;

function Next(X: Integer): Integer;
begin
  Inc(Calls);
  Result := X;
end;

function Joined(X: Integer): string;
begin
  Result := '';
  if (X in [1, 3..5]) and not (X in [4]) then
    Result := Result + 'a';
  if (X in [7]) or (X + 1 in [2, 6..7]) then
    Result := Result + 'o';
  while X in [10..12] do
  begin
    Result := Result + 'w';
    X := X + 1;
  end;
end;

begin
  for var I := -1 to 35 do
    Write(Mark(I in Eight, IfEight(I), not (I in Eight)));
  WriteLn;
  for var I := -1 to 35 do
    Write(Mark(I in Nine, IfNine(I), not (I in Nine)));
  WriteLn;
  for var I := -1 to 10 do
    Write(Mark(I in Typed, IfTyped(I), not (I in Typed)));
  WriteLn;
  // Outside the range of the type, unchecked
  for var I := -1 to 9 do
    Write(Mark(TOp(I) in [TOp.B..TOp.D, TOp.H], IfOp(TOp(I)), not (TOp(I) in [TOp.B..TOp.D, TOp.H])));
  WriteLn;
  for var Ch in [#0, #1, #96, 'a', 'z', #123, 'ぁ', 'あ', 'ぃ', #$D7FF, #$D800, #$DFFF, #$E000,
      #$FFFE, #$FFFF] do
    Write(Mark(Ch in Wide, IfWide(Ch), not (Ch in Wide)));
  WriteLn;

  // Integers out of 0..65535 are in no set
  var Low64 := Low(Int64);
  var High64 := High(UInt64);
  var Over: Int64 := 65536 + 5;
  WriteLn(Low64 in [0..65535], ' ', High64 in [0..65535], ' ', High64 in [0, 65535], ' ',
    Over in [5], ' ', Over in [0..65535], ' ', Over - 6 in [0..65535]);
  // The sum of two Bytes does not wrap, unless it is cast
  var Small: Byte := 255;
  WriteLn(Byte(Small + 1) in [0], ' ', Small + 1 in [0], ' ', Small + 1 in [256]);
  // Under {$Q-} a sum wraps to its type before it is tested, as a value and as a condition
  {$Q-}
  var Max := High(Cardinal);
  Write(Max + 1 in [0], ' ', Max + 3 in [1, 2..4], ' ', Max + 1 in [1, 2..4]);
  if Max + 1 in [0] then
    Write(' zero');
  if Max + 3 in [1, 2..4] then
    Write(' two');
  WriteLn;
  {$Q+}

  // The left operand is evaluated once, whatever the set
  WriteLn(Next(3) in [], ' ', Next(3) in [3], ' ', Next(3) in [1, 3, 5], ' ', Next(3) in Nine, ' ',
    Calls);
  if Next(3) in [] then
    WriteLn('in the empty set');
  if not (Next(29) in Eight) then
    WriteLn('not in Eight');
  WriteLn(Calls);

  // The result goes into the variable that is tested
  var T := True;
  T := T in [False];
  Write(T, ' ');
  T := T in [False];
  Write(T, ' ');
  T := (T in [False..True]) = (T in [False]);
  WriteLn(T);
  // `in` after another comparison, without parentheses
  var Text := 'b';
  WriteLn(Text = 'b' in [True], ' ', Text = 'c' in [True], ' ', 1 + 2 = 3 in [False], ' ',
    Calls + 1 in [8..9] = True, ' ', Calls in [6] in [True], ' ', Calls in [6] in [False]);

  for var I := 0 to 11 do
    Write(Joined(I), ';');
  WriteLn;
end.
