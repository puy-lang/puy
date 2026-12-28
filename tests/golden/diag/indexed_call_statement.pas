program IndexedCallStatement;

// Check indexed callees and their arguments, suppressing cascades for error types.
type
  TRow = record
    H: array of Integer;
  end;
  TBox = class
    function GetItem(I: Integer): Integer;
    property Items[I: Integer]: Integer read GetItem; default;
  end;

function TBox.GetItem(I: Integer): Integer;
begin
  Result := I;
end;

procedure Check;
var
  A: array of Integer;
  S: array[0..1] of Integer;
  RA: array of TRow;
  B: TBox;
  Bad: array of TMissing;
begin
  A[0](5);
  A[0]();
  A[0](Baz);
  S[0](5);
  RA[0].H[0](1);
  B[0](5);
  Bad[0](5);
end;

begin
  Check;
end.
