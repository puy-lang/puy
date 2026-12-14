program StringListComparePaths;

// Sort, Find and IndexOf of TStringList compare directly when CompareStrings is not overridden
// (docs/spec/stdlib/System.Classes/TStringList.md 3.2), and must give the order CompareStrings
// gives: checked against CustomSort with the same comparison on lines that differ in case only
// (the sort is stable) and with objects that follow their lines. A descendant that overrides
// CompareStrings or Get still has its methods called, and OnChanging may change the list
// before the sort compares it. Also the capacity below the count, and the growth of the
// capacity, which is that of TList<T>.

uses System.SysUtils, System.Classes, System.Generics.Collections;

type
  // Orders by length, then by code point.
  TByLength = class(TStringList)
  protected
    function CompareStrings(const S1, S2: string): Integer; override;
  end;

  // Reads every line in upper case.
  TUpper = class(TStringList)
  protected
    function Get(Index: Integer): string; override;
  end;

  TTag = class
  public
    N: Integer;
    constructor Create(AN: Integer);
  end;

  TEdit = class
  public
    procedure Rewrite(Sender: TObject);
    procedure Grow(Sender: TObject);
  end;

function TByLength.CompareStrings(const S1, S2: string): Integer;
begin
  Result := Length(S1) - Length(S2);
  if Result = 0 then
    Result := CompareStr(S1, S2);
end;

function TUpper.Get(Index: Integer): string;
begin
  Result := UpperCase(inherited Get(Index));
end;

constructor TTag.Create(AN: Integer);
begin
  inherited Create;
  N := AN;
end;

procedure TEdit.Rewrite(Sender: TObject);
begin
  var L := TStringList(Sender);
  L.OnChanging := nil;
  L[0] := 'zzz';
end;

procedure TEdit.Grow(Sender: TObject);
begin
  var L := TStringList(Sender);
  L.OnChanging := nil;
  L.Add('aaa');
end;

// CompareStrings of TStringList, through the comparison of CustomSort.
function ByCompareStrings(List: TStringList; Index1, Index2: Integer): Integer;
begin
  if List.CaseSensitive then
    Result := CompareStr(List[Index1], List[Index2])
  else
    Result := AnsiCompareText(List[Index1], List[Index2]);
end;

function Lines(L: TStringList): string;
var
  I: Integer;
begin
  Result := '';
  for I := 0 to L.Count - 1 do
    Result := Result + L[I] + '#' + IntToStr(TTag(L.Objects[I]).N) + ' ';
end;

// Sorts the same lines with Sort and with CustomSort, and tells whether they agree.
procedure SameOrder(CaseSensitive: Boolean; Count: Integer);
const
  Words: array[0..5] of string = ('b', 'B', 'ä', 'Ä', 'ab', 'Ab');
var
  A, B: TStringList;
  I: Integer;
begin
  A := TStringList.Create(True);
  B := TStringList.Create(True);
  A.CaseSensitive := CaseSensitive;
  B.CaseSensitive := CaseSensitive;
  for I := 0 to Count - 1 do
  begin
    var S := Words[(I * 7) mod 6] + IntToStr(I div 50);
    A.AddObject(S, TTag.Create(I));
    B.AddObject(S, TTag.Create(I));
  end;
  A.Sort;
  B.CustomSort(ByCompareStrings);
  WriteLn(CaseSensitive, ' ', Count, ': ', Lines(A) = Lines(B));
  if Count <= 12 then
    WriteLn('  ', Lines(A));
  A.Free;
  B.Free;
end;

var
  L: TStringList;
  I: Integer;
begin
  SameOrder(True, 12);
  SameOrder(False, 12);
  SameOrder(True, 200);
  SameOrder(False, 200);

  L := TStringList.Create;
  L.CommaText := 'B,a,b,A';
  WriteLn(L.IndexOf('b'), ' ', L.IndexOf('ä'));
  L.CaseSensitive := True;
  WriteLn(L.IndexOf('b'), ' ', L.IndexOf('A'), ' ', L.IndexOf('c'));
  L.Sorted := True;
  I := -1;
  WriteLn(L.CommaText, ' ', L.Find('a', I), ' ', I, ' ', L.IndexOf('B'));
  L.CaseSensitive := False;
  WriteLn(L.CommaText, ' ', L.Find('A', I), ' ', I, ' ', L.IndexOf('c'));
  L.Free;

  var Len := TByLength.Create;
  Len.CommaText := 'ccc,a,bb,aa,b';
  Len.Sort;
  WriteLn('by length: ', Len.CommaText, ' ', Len.IndexOf('bb'), ' ', Len.IndexOf('BB'));
  Len.Sorted := True;
  Len.Add('dddd');
  Len.Add('c');
  WriteLn('sorted by length: ', Len.CommaText, ' ', Len.Find('aa', I), ' ', I);
  Len.Free;

  var Up := TUpper.Create;
  Up.CaseSensitive := True;
  Up.CommaText := 'x,y';
  WriteLn('upper: ', Up.IndexOf('Y'), ' ', Up.IndexOf('y'));
  Up.Free;

  // OnChanging changes a string, then the count, before the sort compares the lines
  var E := TEdit.Create;
  L := TStringList.Create;
  L.CommaText := 'b,c,a';
  L.OnChanging := E.Rewrite;
  L.Sort;
  WriteLn('rewritten: ', L.CommaText);
  L.OnChanging := E.Grow;
  try
    L.Sort;
  except
    on X: EInvalidOperation do
      WriteLn(X.Message);
  end;
  WriteLn('grown: ', L.CommaText);
  E.Free;

  L.Capacity := 10;
  WriteLn(L.Capacity);
  try
    L.Capacity := 2;
  except
    on X: ERangeError do
      WriteLn(X.Message);
  end;
  L.Free;

  // The capacity grows as that of TList<T> (docs/spec/collections.md 3.5)
  L := TStringList.Create;
  var Same := TList<string>.Create;
  var Equal := True;
  for I := 1 to 40 do
  begin
    L.Add(IntToStr(I));
    Same.Add(IntToStr(I));
    Equal := Equal and (L.Capacity = Same.Capacity);
    if I <= 9 then
      Write(L.Capacity, ' ');
  end;
  WriteLn(Equal, ' ', L.Capacity);
  Same.Free;
  L.Free;
end.
