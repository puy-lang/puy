program Sections;
const
  Limit = 10;
  Name: string = 'x'; // two on one line
  Pi2 = 2 * 3.14;
type
  TColor = (Red, Green, Blue);
  TRange = 1..9;
  TNumbers = array[0..9] of Integer;
  TSet = set of TColor;
  TProc = reference to procedure(const S: string);
  TFunc = function(X: Integer): Integer;
  EFailure = class(Exception);
  TList2 = TList<TList<Integer>>;
var
  I, J: Integer;
  Text: string;

  Last: TColor;
resourcestring
  SHello = 'hello';
begin
end.
