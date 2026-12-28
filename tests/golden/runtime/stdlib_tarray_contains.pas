program StdlibTArrayContains;

// TArray.Contains<T> compares with the default equality of T, as TList<T>.Contains does
// (collections.md 10.4, equality.md 4): strings by value, records by their fields, classes by
// identity, and a NaN equals a NaN.

uses System.SysUtils, System.Generics.Collections;

type
  TPoint = record
    X, Y: Integer;
  end;

function Point(X, Y: Integer): TPoint;
begin
  Result := Default(TPoint);
  Result.X := X;
  Result.Y := Y;
end;

var
  A: TArray<string>;
  Fixed: array[1..3] of Integer;
  P: TArray<TPoint>;
  X, Y: TObject;
  Zero: Double;
begin
  WriteLn(TArray.Contains<string>(A, ''));
  A := ['a', 'x' + IntToStr(1)];
  WriteLn(TArray.Contains<string>(A, 'x1'), ' ', TArray.Contains<string>(A, 'X1'));
  Fixed := [1, 2, 3];
  WriteLn(TArray.Contains<Integer>(Fixed, 3), ' ', TArray.Contains<Integer>(Fixed, 4));
  P := [Point(1, 2), Point(3, 4)];
  WriteLn(TArray.Contains<TPoint>(P, Point(3, 4)), ' ', TArray.Contains<TPoint>(P, Point(4, 3)));
  X := TObject.Create;
  Y := TObject.Create;
  WriteLn(TArray.Contains<TObject>([X, nil], X), ' ', TArray.Contains<TObject>([X, nil], Y));
  X.Free;
  Y.Free;
  Zero := 0;
  WriteLn(TArray.Contains<Double>([1.0, 0.0 / Zero], 0.0 / Zero));
end.
