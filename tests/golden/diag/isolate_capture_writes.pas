program IsolateCaptureWrites;

// E0791 (isolates.md 2.4): an anonymous method passed to another isolate gets a copy of the
// variables it captures, so it cannot write them (the rule of a `const` parameter). A record
// method called on one works on a copy, a global variable and the anonymous method's own
// variables can be written, and a `const` parameter stays E0707.

uses
  Puy.Isolates;

type
  TRec = record
    N: Integer;
    procedure Bump;
  end;

var
  Total: Integer;

procedure TRec.Bump;
begin
  Inc(N);
end;

procedure Twice(var X: Integer);
begin
  X := X * 2;
end;

procedure Work(const C: Integer);
var
  S: string;
  I: Integer;
  R: TRec;
  A: TArray<Integer>;
  P: TIsolateProc;
begin
  S := 'a';
  I := 1;
  R := Default(TRec);
  A := [1, 2];
  P := procedure
    var
      Own: Integer;
    begin
      S := 'b';
      Inc(I);
      R.N := 2;
      Twice(I);
      A[0] := 3;
      SetLength(A, 3);
      R.Bump;
      Total := Total + I;
      Own := I;
      Inc(Own);
      WriteLn(Own, C);
    end;
  P := procedure
    begin
      C := 1;
    end;
  WriteLn(S);
end;

begin
  Work(1);
end.
