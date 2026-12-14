unit System.Generics.Collections.Internal;

interface

uses
  System.SysUtils;

function GrownCapacity(Current: Integer): Integer;
function CapacityError(const Kind: string; Value, Count: Integer): ERangeError;

implementation

// Double the capacity within 4..MaxInt (docs/spec/collections.md 3.5).
function GrownCapacity(Current: Integer): Integer;
begin
  if Current < 2 then
    Result := 4
  else if Current > MaxInt div 2 then
    Result := MaxInt
  else
    Result := Current * 2;
end;

// Capacity below the count (docs/spec/collections.md 3.2). Kind is `stack`, `queue`, ...
function CapacityError(const Kind: string; Value, Count: Integer): ERangeError;
begin
  Result := ERangeError.Create(
    Format(
      '%s capacity %d is less than the count %d',
      [Kind, Value, Count]
    )
  );
end;

end.
