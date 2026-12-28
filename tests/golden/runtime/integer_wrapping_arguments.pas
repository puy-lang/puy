program IntegerWrappingArguments;

// The arguments of MultiplyHigh and ShiftRightArithmetic are converted to the types of the
// parameters under the checks of the caller, though the members compute without checks
// (spec/stdlib/System/Helpers.md 2.1.1): the inlining of the calls must not lose the check.
// Truncate passes the bits of any value.

{$R+}

procedure Checked(I: Integer; U: UInt64; Count: Int64);
begin
  WriteLn(UInt64.MultiplyHigh(UInt64.Truncate(I), 2));
  WriteLn(Int64.MultiplyHigh(Int64.Truncate(U), 2));
  WriteLn(I.ShiftRightArithmetic(Integer.Truncate(Count)));
  try
    WriteLn(UInt64.MultiplyHigh(I, 2));
  except
    on E: ERangeError do
      WriteLn(E.Message);
  end;
  try
    WriteLn(Int64.MultiplyHigh(U, 2));
  except
    on E: ERangeError do
      WriteLn(E.Message);
  end;
  try
    WriteLn(I.ShiftRightArithmetic(Count));
  except
    on E: ERangeError do
      WriteLn(E.Message);
  end;
end;

{$R-}

procedure Unchecked(I: Integer; U: UInt64; Count: Int64);
begin
  WriteLn(UInt64.MultiplyHigh(I, 2));
  WriteLn(Int64.MultiplyHigh(U, 2));
  WriteLn(I.ShiftRightArithmetic(Count));
end;

begin
  Checked(-9, High(UInt64), 4294967297);
  Unchecked(-9, High(UInt64), 4294967297);
end.
