program CaseManyLabels;

// A `case` with many labels is a binary search (semantics.md 4.10), and the arm it picks is the
// one of the label with the value, however the labels are ordered: values with gaps, negative ones
// and ones past the 8-bit immediates, ranges, an enumeration, `Char`, no `else`, arms that leave
// a loop, a selector with a side effect, and large arms in a loop.

type
  TOp = (opA, opB, opC, opD, opE, opF, opG, opH, opI, opJ, opK, opL, opM, opN, opO, opP, opQ, opR);
  TSmall = -20..20;

var
  Calls: Integer;

function Singles(N: Integer): Integer;
begin
  Result := 0;
  case N of
    7: Result := 1;
    -30: Result := 2;
    0: Result := 3;
    41: Result := 4;
    12: Result := 5;
    -128: Result := 6;
    3: Result := 7;
    -129: Result := 8;
    127: Result := 9;
    18: Result := 10;
    128: Result := 11;
    5: Result := 12;
    -1: Result := 13;
    60: Result := 14;
    24: Result := 15;
    1000: Result := 16;
    33: Result := 17;
    -7: Result := 18;
    40: Result := 19;
    100000: Result := 20;
  end;
end;

// Adjacent labels and ranges of one arm, ranges next to those of other arms, and gaps
function Ranges(N: Integer): Integer;
begin
  Result := 0;
  case N of
    50..59: Result := 1;
    -5..-3, -2, -1: Result := 2;
    0: Result := 3;
    1..9, 10, 12: Result := 4;
    11: Result := 5;
    13..20: Result := 6;
    22..22: Result := 7;
    300..400, 401..500: Result := 8;
    -400..-200: Result := 9;
    60, 62, 64: Result := 10;
    61, 63: Result := 11;
  else
    Result := -1;
  end;
end;

function Op(O: TOp): Integer;
begin
  Result := 0;
  case O of
    TOp.opR: Result := 18;
    TOp.opQ: Result := 17;
    TOp.opA: Result := 1;
    TOp.opB: Result := 2;
    TOp.opC: Result := 3;
    TOp.opD: Result := 4;
    TOp.opE: Result := 5;
    TOp.opF: Result := 6;
    TOp.opG: Result := 7;
    TOp.opH: Result := 8;
    TOp.opI: Result := 9;
    TOp.opJ: Result := 10;
    TOp.opK: Result := 11;
    TOp.opL: Result := 12;
    TOp.opM: Result := 13;
    TOp.opN: Result := 14;
    TOp.opO: Result := 15;
    TOp.opP: Result := 16;
  end;
end;

function Kind(C: Char): Integer;
begin
  Result := 0;
  case C of
    'a'..'f', 'A'..'F': Result := 1;
    'g'..'z', 'G'..'Z': Result := 2;
    '0'..'9': Result := 3;
    ' ', #9, #10, #13: Result := 4;
    '+': Result := 5;
    '-': Result := 6;
    '*', '/': Result := 7;
    #0: Result := 8;
    #$3042..#$3096: Result := 9;
    #$FFFF: Result := 10;
  end;
end;

function Small(N: TSmall): Integer;
begin
  Result := 0;
  case N of
    -20: Result := 1;
    -19..-10: Result := 2;
    -9: Result := 3;
    -8: Result := 4;
    -7: Result := 5;
    -6: Result := 6;
    -5..0: Result := 7;
    1: Result := 8;
    2: Result := 9;
    3: Result := 10;
    4: Result := 11;
    5: Result := 12;
    6: Result := 13;
    7: Result := 14;
    8..19: Result := 15;
    20: Result := 16;
  end;
end;

function Next: Integer;
begin
  Calls := Calls + 1;
  Result := Calls;
end;

procedure Loop;
var
  I, N: Integer;
begin
  N := 0;
  for I := 1 to 30 do
    case I of
      1, 3, 5, 7, 9: Continue;
      2, 4, 6, 8: N := N + 1;
      10: N := N + 10;
      12: N := N + 100;
      14: N := N + 1000;
      16: ;
      18: N := N + 10000;
      20: N := N + 100000;
      22: Break;
      24, 26, 28: N := -1;
    else
      N := N + 2;
    end;
  WriteLn(N);
end;

// Labels past the 8-bit immediates in a loop (their constants are loaded before it), with arms so
// long that the search reaches most of them only by a longer jump
procedure FarArms;
var
  I, A, B: Integer;
begin
  A := 0;
  B := 0;
  for I := 995 to 1100 do
    case I of
      1000:
        begin
          A := A + 1;
          B := (B xor A) + 0;
          A := A + 1;
          B := (B xor A) + 1;
          A := A + 1;
          B := (B xor A) + 2;
          A := A + 1;
          B := (B xor A) + 3;
          A := A + 1;
          B := (B xor A) + 4;
        end;
      1005:
        begin
          A := A + 2;
          B := (B xor A) + 1;
          A := A + 2;
          B := (B xor A) + 2;
          A := A + 2;
          B := (B xor A) + 3;
          A := A + 2;
          B := (B xor A) + 4;
          A := A + 2;
          B := (B xor A) + 5;
        end;
      1010:
        begin
          A := A + 3;
          B := (B xor A) + 2;
          A := A + 3;
          B := (B xor A) + 3;
          A := A + 3;
          B := (B xor A) + 4;
          A := A + 3;
          B := (B xor A) + 5;
          A := A + 3;
          B := (B xor A) + 6;
        end;
      1015:
        begin
          A := A + 4;
          B := (B xor A) + 3;
          A := A + 4;
          B := (B xor A) + 4;
          A := A + 4;
          B := (B xor A) + 5;
          A := A + 4;
          B := (B xor A) + 6;
          A := A + 4;
          B := (B xor A) + 7;
        end;
      1020:
        begin
          A := A + 5;
          B := (B xor A) + 4;
          A := A + 5;
          B := (B xor A) + 5;
          A := A + 5;
          B := (B xor A) + 6;
          A := A + 5;
          B := (B xor A) + 7;
          A := A + 5;
          B := (B xor A) + 8;
        end;
      1025:
        begin
          A := A + 6;
          B := (B xor A) + 5;
          A := A + 6;
          B := (B xor A) + 6;
          A := A + 6;
          B := (B xor A) + 7;
          A := A + 6;
          B := (B xor A) + 8;
          A := A + 6;
          B := (B xor A) + 9;
        end;
      1030:
        begin
          A := A + 7;
          B := (B xor A) + 6;
          A := A + 7;
          B := (B xor A) + 7;
          A := A + 7;
          B := (B xor A) + 8;
          A := A + 7;
          B := (B xor A) + 9;
          A := A + 7;
          B := (B xor A) + 10;
        end;
      1035:
        begin
          A := A + 8;
          B := (B xor A) + 7;
          A := A + 8;
          B := (B xor A) + 8;
          A := A + 8;
          B := (B xor A) + 9;
          A := A + 8;
          B := (B xor A) + 10;
          A := A + 8;
          B := (B xor A) + 11;
        end;
      1040:
        begin
          A := A + 9;
          B := (B xor A) + 8;
          A := A + 9;
          B := (B xor A) + 9;
          A := A + 9;
          B := (B xor A) + 10;
          A := A + 9;
          B := (B xor A) + 11;
          A := A + 9;
          B := (B xor A) + 12;
        end;
      1045:
        begin
          A := A + 10;
          B := (B xor A) + 9;
          A := A + 10;
          B := (B xor A) + 10;
          A := A + 10;
          B := (B xor A) + 11;
          A := A + 10;
          B := (B xor A) + 12;
          A := A + 10;
          B := (B xor A) + 13;
        end;
      1050:
        begin
          A := A + 11;
          B := (B xor A) + 10;
          A := A + 11;
          B := (B xor A) + 11;
          A := A + 11;
          B := (B xor A) + 12;
          A := A + 11;
          B := (B xor A) + 13;
          A := A + 11;
          B := (B xor A) + 14;
        end;
      1055:
        begin
          A := A + 12;
          B := (B xor A) + 11;
          A := A + 12;
          B := (B xor A) + 12;
          A := A + 12;
          B := (B xor A) + 13;
          A := A + 12;
          B := (B xor A) + 14;
          A := A + 12;
          B := (B xor A) + 15;
        end;
      1060:
        begin
          A := A + 13;
          B := (B xor A) + 12;
          A := A + 13;
          B := (B xor A) + 13;
          A := A + 13;
          B := (B xor A) + 14;
          A := A + 13;
          B := (B xor A) + 15;
          A := A + 13;
          B := (B xor A) + 16;
        end;
      1065:
        begin
          A := A + 14;
          B := (B xor A) + 13;
          A := A + 14;
          B := (B xor A) + 14;
          A := A + 14;
          B := (B xor A) + 15;
          A := A + 14;
          B := (B xor A) + 16;
          A := A + 14;
          B := (B xor A) + 17;
        end;
      1070:
        begin
          A := A + 15;
          B := (B xor A) + 14;
          A := A + 15;
          B := (B xor A) + 15;
          A := A + 15;
          B := (B xor A) + 16;
          A := A + 15;
          B := (B xor A) + 17;
          A := A + 15;
          B := (B xor A) + 18;
        end;
      1075:
        begin
          A := A + 16;
          B := (B xor A) + 15;
          A := A + 16;
          B := (B xor A) + 16;
          A := A + 16;
          B := (B xor A) + 17;
          A := A + 16;
          B := (B xor A) + 18;
          A := A + 16;
          B := (B xor A) + 19;
        end;
      1080:
        begin
          A := A + 17;
          B := (B xor A) + 16;
          A := A + 17;
          B := (B xor A) + 17;
          A := A + 17;
          B := (B xor A) + 18;
          A := A + 17;
          B := (B xor A) + 19;
          A := A + 17;
          B := (B xor A) + 20;
        end;
      1085:
        begin
          A := A + 18;
          B := (B xor A) + 17;
          A := A + 18;
          B := (B xor A) + 18;
          A := A + 18;
          B := (B xor A) + 19;
          A := A + 18;
          B := (B xor A) + 20;
          A := A + 18;
          B := (B xor A) + 21;
        end;
      1090:
        begin
          A := A + 19;
          B := (B xor A) + 18;
          A := A + 19;
          B := (B xor A) + 19;
          A := A + 19;
          B := (B xor A) + 20;
          A := A + 19;
          B := (B xor A) + 21;
          A := A + 19;
          B := (B xor A) + 22;
        end;
      1095:
        begin
          A := A + 20;
          B := (B xor A) + 19;
          A := A + 20;
          B := (B xor A) + 20;
          A := A + 20;
          B := (B xor A) + 21;
          A := A + 20;
          B := (B xor A) + 22;
          A := A + 20;
          B := (B xor A) + 23;
        end;
    else
      B := B + 1;
    end;
  WriteLn(A, ' ', B);
end;

var
  I, K: Integer;
  O: TOp;
begin
  Calls := 0;
  for I := -131 to 130 do
    if Singles(I) <> 0 then
      Write(I, '=', Singles(I), ' ');
  WriteLn(Singles(999), ' ', Singles(1000), ' ', Singles(1001), ' ', Singles(99999), ' ',
    Singles(100000), ' ', Singles(100001), ' ', Singles(Low(Integer)), ' ', Singles(High(Integer)));
  for I := -7 to 66 do
    Write(Ranges(I), ' ');
  WriteLn;
  WriteLn(Ranges(-401), ' ', Ranges(-400), ' ', Ranges(-300), ' ', Ranges(-200), ' ', Ranges(-199));
  WriteLn(Ranges(299), ' ', Ranges(300), ' ', Ranges(400), ' ', Ranges(401), ' ', Ranges(500), ' ',
    Ranges(501));
  for O := Low(TOp) to High(TOp) do
    Write(Op(O), ' ');
  WriteLn;
  for I := 0 to 127 do
    Write(Kind(Chr(I)));
  WriteLn;
  WriteLn(Kind(#$3041), ' ', Kind(#$3042), ' ', Kind(#$3096), ' ', Kind(#$3097), ' ', Kind(#$FFFE),
    ' ', Kind(#$FFFF));
  for I := -20 to 20 do
    Write(Small(I), ' ');
  WriteLn;
  Loop;
  FarArms;
  K := 0;
  for I := 1 to 20 do
    case Next of
      1: K := K + 1;
      2: K := K + 2;
      3: K := K + 3;
      4: K := K + 4;
      5: K := K + 5;
      6: K := K + 6;
      7: K := K + 7;
      8: K := K + 8;
      9: K := K + 9;
      10: K := K + 10;
      11: K := K + 11;
      12: K := K + 12;
      13: K := K + 13;
      14: K := K + 14;
      15: K := K + 15;
      16: K := K + 16;
      17: K := K + 17;
      18: K := K + 18;
    end;
  WriteLn(K, ' ', Calls);
end.
