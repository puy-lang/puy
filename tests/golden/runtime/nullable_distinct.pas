program NullableDistinct;

// An `Implicit` / `Explicit` taking a distinct type (`TDateTime`, `type Integer`) converts a value
// of that type as written (objects.md 11.4): `Nullable<TDateTime>` from a `TDateTime` variable and
// from a function returning `TDateTime`, `Nullable<TDateTime>(D)`, and a record's own operators
// taking a distinct type. A record declaring both the root type's and the distinct type's
// `Implicit` takes the version for the type as written; one declaring only the root type's
// takes the value as one of its root type.

uses System.SysUtils;

type
  TMeters = type Double;
  TCount = type Integer;

  TLength = record
    Value: Double;
    Explicitly: Boolean;
    class operator Implicit(const A: TMeters): TLength;
    class operator Explicit(const A: TMeters): TLength;
  end;

class operator TLength.Implicit(const A: TMeters): TLength;
begin
  Result := Default(TLength);
  Result.Value := A;
  Result.Explicitly := False;
end;

class operator TLength.Explicit(const A: TMeters): TLength;
begin
  Result := Default(TLength);
  Result.Value := A;
  Result.Explicitly := True;
end;

type
  TBoth = record
    V: Integer;
    class operator Implicit(const A: Double): TBoth;
    class operator Implicit(const A: TMeters): TBoth;
  end;

  TRootOnly = record
    V: Double;
    class operator Implicit(const A: Double): TRootOnly;
  end;

class operator TBoth.Implicit(const A: Double): TBoth;
begin
  Result := Default(TBoth);
  Result.V := 1;
end;

class operator TBoth.Implicit(const A: TMeters): TBoth;
begin
  Result := Default(TBoth);
  Result.V := 2;
end;

class operator TRootOnly.Implicit(const A: Double): TRootOnly;
begin
  Result := Default(TRootOnly);
  Result.V := A;
end;

procedure Show(const L: TLength);
begin
  WriteLn(L.Value:0:1, ' ', L.Explicitly);
end;

var
  D: TDateTime;
  N: Nullable<TDateTime>;
  C: TCount;
  NC: Nullable<TCount>;
  M: TMeters;
  L: TLength;
  B: TBoth;
  R: TRootOnly;
  X: Double;
begin
  D := EncodeDate(2026, 11, 1);
  N := D;
  WriteLn(N.HasValue, ' ', FormatDateTime('yyyy-mm-dd', N.Value));
  D := D + 1;
  N := Nullable<TDateTime>(D);
  WriteLn(N.HasValue, ' ', FormatDateTime('yyyy-mm-dd', N.Value));
  N.Clear;
  N := EncodeDate(2026, 12, 5);
  WriteLn(N.HasValue, ' ', FormatDateTime('yyyy-mm-dd', N.Value));

  C := 7;
  NC := C;
  WriteLn(NC.HasValue, ' ', NC.Value);
  NC := Nullable<TCount>(C);
  WriteLn(NC.Value);

  M := 2.5;
  L := M;
  Show(L);
  Show(TLength(M));
  Show(M);

  B := M;
  WriteLn(B.V);
  B := TBoth(M);
  WriteLn(B.V);
  X := M;
  B := X;
  WriteLn(B.V);
  R := M;
  WriteLn(R.V:0:1);
  R := TRootOnly(M);
  WriteLn(R.V:0:1);
end.
