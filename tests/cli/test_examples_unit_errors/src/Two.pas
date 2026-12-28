// Its error is the one reported, not that of Zero, whose example takes less to compile and is
// done first when the examples are compiled on several threads.
unit Two;

interface

uses
  System.Classes, System.JSON;

/// ```pascal
/// WriteLn(Second); // => 2
/// ```
function Second: Integer;

implementation

function Second: Integer;
begin
  Result := MissingTwo;
end;

end.
