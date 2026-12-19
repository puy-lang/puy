program TextStats;

// A Web app: the page (web/index.html, web/app.js, web/style.css) sends the text typed in it to
// the program, which counts its characters, words and lines and finds the words used most. The
// page calls Pascal with `run.call` (docs/guide/web.md, Puy.Browser), and the values travel as
// JSON (System.JSON).
//
// In the Playground, "Open page" builds it and opens the page in the preview. With puy, build it
// with `puy build --target web main.pas` inside this folder and serve dist/web/main/ over HTTP:
// the files of web/ are copied there, web/index.html as the page.

uses
  Puy.Browser,
  System.Generics.Collections,
  System.Generics.Defaults,
  System.JSON,
  System.SysUtils;

const
  // How many of the words used most the answer lists
  TopWords = 5;

type
  TWordCount = record
    Word: string;
    Count: Integer;
  end;

// Whether the character at I of Text belongs to a word: a letter or a digit, or an apostrophe
// between them (Started says a word has started before I)
function InWord(const Text: string; I: Integer; Started: Boolean): Boolean;
begin
  if Text[I].IsLetterOrDigit then
    Exit(True);
  Result := (Text[I] = '''') and Started and (I < Length(Text)) and Text[I + 1].IsLetterOrDigit;
end;

// The words of Text in lower case, in the order they come: runs of letters and digits, with an
// apostrophe inside a word kept ("don't" is one word)
function SplitWords(const Text: string): TArray<string>;
var
  Words: TList<string>;
  Current: string;
begin
  Words := TList<string>.Create;
  try
    Current := '';
    for var I := 1 to Length(Text) do
    begin
      if InWord(Text, I, Current <> '') then
        Current := Current + Text[I].ToLower
      else if Current <> '' then
      begin
        Words.Add(Current);
        Current := '';
      end;
    end;
    if Current <> '' then
      Words.Add(Current);
    Result := Words.ToArray;
  finally
    Words.Free;
  end;
end;

// The lines of Text: none when it is empty, and a last line without a line break counts
function CountLines(const Text: string): Integer;
begin
  if Text = '' then
    Exit(0);
  Result := 1;
  for var I := 1 to Length(Text) do
    if (Text[I] = #10) and (I < Length(Text)) then
      Inc(Result);
end;

// The words used most, the most used first; words used as often keep the order they first came in
function MostUsed(const Words: TArray<string>; Limit: Integer): TArray<TWordCount>;
var
  Counts: TDictionary<string, Integer>;
  Sorted: TList<TWordCount>;
begin
  Counts := TDictionary<string, Integer>.Create;
  Sorted := TList<TWordCount>.Create;
  try
    for var W in Words do
    begin
      var N: Integer;
      if Counts.TryGetValue(W, N) then
        Counts[W] := N + 1
      else
        Counts.Add(W, 1);
    end;
    // The dictionary keeps the order of insertion, and the sort is stable
    for var Pair in Counts do
    begin
      var Item := Default(TWordCount);
      Item.Word := Pair.Key;
      Item.Count := Pair.Value;
      Sorted.Add(Item);
    end;
    Sorted.Sort(
      TComparer<TWordCount>.Construct(
        function(const Left, Right: TWordCount): Integer
        begin
          Result := KeyCompare(Right.Count, Left.Count);
        end
      )
    );
    if Sorted.Count > Limit then
      Sorted.Count := Limit;
    Result := Sorted.ToArray;
  finally
    Sorted.Free;
    Counts.Free;
  end;
end;

begin
  // analyze(text): {"characters": .., "words": .., "lines": .., "top": [{"word": .., "count": ..}]}
  TBrowser.Expose(
    'analyze',
    function(const Args: TJSONArray): TJSONValue
    begin
      var Text := Args[0].Value;
      var Words := SplitWords(Text);
      var Top := TJSONArray.Create;
      for var Item in MostUsed(Words, TopWords) do
      begin
        var Entry := TJSONObject.Create;
        Entry.AddPair('word', Item.Word);
        Entry.AddPair('count', TJSONNumber.Create(Item.Count));
        Top.Add(Entry);
      end;
      var Answer := TJSONObject.Create;
      Answer.AddPair('characters', TJSONNumber.Create(Length(Text)));
      Answer.AddPair('words', TJSONNumber.Create(Length(Words)));
      Answer.AddPair('lines', TJSONNumber.Create(CountLines(Text)));
      Answer.AddPair('top', Top);
      Result := Answer;
    end
  );
  WriteLn('waiting for the page to call analyze');
  TBrowser.Run;
end.
