constructor TRgbaColor.Create(R, G, B: Byte; A: Byte);
begin
  Self.R := R;
  Self.G := G;
  Self.B := B;
  Self.A := A;
end;

class operator TRgbaColor.Implicit(Value: Cardinal): TRgbaColor;
begin
  Result := TRgbaColor.Create(
    Byte(Value shr 24),
    Byte(Value shr 16 and $FF),
    Byte(Value shr 8 and $FF),
    Byte(Value and $FF)
  );
end;
