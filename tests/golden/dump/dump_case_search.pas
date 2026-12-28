program DumpCaseSearch;

// The bytecode of a `case` with more than 16 tests (semantics.md 4.10): a binary search over the
// values, with adjacent labels of one arm as one range, bounds already known not compared, and
// the `else` part after the search. With 16 tests (`Few`) the labels are compared in order.

function Many(N: Integer): Integer;
begin
  Result := 0;
  case N of
    20: Result := 1;
    1, 2, 3: Result := 2;
    4: Result := 3;
    5: Result := 4;
    6: Result := 5;
    7..9: Result := 6;
    11: Result := 7;
    12: Result := 8;
    -300: Result := 9;
    1000..2000: Result := 10;
    30: Result := 11;
    31: Result := 12;
    32: Result := 13;
  else
    Result := 14;
  end;
end;

function Few(N: Integer): Integer;
begin
  Result := 0;
  case N of
    16, 14, 12, 10, 8, 6, 4, 2: Result := 1;
    1, 3, 5, 7, 9, 11, 13, 15: Result := 2;
  end;
end;

begin
  WriteLn(Many(9), Few(9));
end.
