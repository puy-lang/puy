type
  // docs/spec/stdlib/System.Classes/TStringList.md 1
  /// What a sorted `TStringList` does with a string it already has: `dupIgnore` leaves it out,
  /// `dupAccept` adds it, `dupError` raises `EStringListError`.
  TDuplicates = (dupIgnore, dupAccept, dupError);

  /// What a sorted `TStringList` does not allow: inserting at an index, changing or reordering
  /// strings, and with `dupError` a string it already has. An index outside the list is
  /// `ERangeError`.
  EStringListError = class(Exception);

  /// An event without arguments besides the object it comes from.
  TNotifyEvent = procedure(Sender: TObject) of object;

  TStrings = class;

  /// What `for ... in` uses to go through a `TStrings`. It goes by index and reads the list as it
  /// is at each step: changing the list meanwhile raises nothing, but may skip or repeat strings.
  TStringsEnumerator = record
  private
    FStrings: TStrings;
    FIndex: Integer;
    function GetCurrent: string;
  public
    function MoveNext: Boolean;
    property Current: string read GetCurrent;
  end;

  /// A list of strings, each with an object; the base of `TStringList`, which is the class to
  /// create. Not reference counted: free it. An index outside the list raises `ERangeError`.
  ///
  /// A descendant overrides `Get`, `GetCount`, `Insert`, `Delete` and `Clear`, and `GetObject` and
  /// `PutObject` to keep objects.
  TStrings = class
  private
    FDelimiter: Char;
    FQuoteChar: Char;
    FNameValueSeparator: Char;
    FStrictDelimiter: Boolean;
    FLineBreak: string;
    FUpdateCount: Integer;
    // The encoding of the last LoadFromStream; a copy owned by the list when it is not one of
    // the standard encodings of TEncoding.
    FEncoding: TEncoding;
    FOwnsEncoding: Boolean;
    function GetCommaText: string;
    procedure SetCommaText(const Value: string);
    function GetDelimitedText: string;
    procedure SetDelimitedText(const Value: string);
    function GetName(Index: Integer): string;
    function GetValue(const Name: string): string;
    procedure SetValue(const Name, Value: string);
    function GetValueFromIndex(Index: Integer): string;
    procedure SetValueFromIndex(Index: Integer; const Value: string);
    function GetRange(const Range: TIndexRange): TArray<string>;
    procedure SetEncoding(Value: TEncoding);
  protected
    function Get(Index: Integer): string; virtual; abstract;
    function GetCount: Integer; virtual; abstract;
    function GetObject(Index: Integer): TObject; virtual;
    procedure Put(Index: Integer; const S: string); virtual;
    procedure PutObject(Index: Integer; AObject: TObject); virtual;
    function GetCapacity: Integer; virtual;
    procedure SetCapacity(NewCapacity: Integer); virtual;
    function GetTextStr: string; virtual;
    procedure SetTextStr(const Value: string); virtual;
    /// Called by the first `BeginUpdate` with `True` and by the last `EndUpdate` with `False`.
    procedure SetUpdateState(Updating: Boolean); virtual;
    /// The order and the equality that `IndexOf`, `IndexOfName` and `Values` use. Here it ignores
    /// case and does not depend on the locale, as `AnsiCompareText`.
    function CompareStrings(const S1, S2: string): Integer; virtual;
    /// How many `BeginUpdate` are still without their `EndUpdate`.
    property UpdateCount: Integer read FUpdateCount;
  public
    constructor Create;
    destructor Destroy; override;
    /// Adds the string and returns its index: the last, or in a sorted `TStringList` the one the
    /// order gives.
    function Add(const S: string): Integer; virtual;
    function AddObject(const S: string; AObject: TObject): Integer; virtual;
    /// Adds `Name`, `NameValueSeparator` and `Value` as one string, even when the name is there
    /// already; set `Values` to replace it. Returns the list, so that calls can be chained.
    function AddPair(const Name, Value: string): TStrings; overload;
    function AddPair(const Name, Value: string; AObject: TObject): TStrings; overload;
    /// `Add` without a result.
    procedure Append(const S: string);
    /// Adds the strings of another list with their objects.
    procedure AddStrings(const Strings: TStrings); overload; virtual;
    procedure AddStrings(const Strings: array of string); overload;
    /// Replaces the strings and the objects by those of `Source`, and takes its `Delimiter`,
    /// `QuoteChar`, `StrictDelimiter`, `NameValueSeparator` and `LineBreak`. `Sorted` and the other
    /// settings of a `TStringList` stay.
    procedure Assign(const Source: TStrings); virtual;
    /// Starts a group of changes: until the matching `EndUpdate`, `OnChange` waits and then comes
    /// once. Put `EndUpdate` in a `finally`.
    procedure BeginUpdate;
    procedure EndUpdate;
    procedure Clear; virtual; abstract;
    procedure Delete(Index: Integer); virtual; abstract;
    /// Exchanges two strings with their objects.
    procedure Exchange(Index1, Index2: Integer); virtual;
    function GetEnumerator: TStringsEnumerator;
    /// The first index of the string, -1 if it is not there. Ignores case, unless a `TStringList`
    /// is `CaseSensitive`.
    function IndexOf(const S: string): Integer; virtual;
    /// The first index of a string with that name before `NameValueSeparator`, compared as
    /// `IndexOf` does; -1 if there is none.
    function IndexOfName(const Name: string): Integer; virtual;
    /// The first index with that object, -1 if it is not there.
    function IndexOfObject(AObject: TObject): Integer; virtual;
    /// Puts the string before the one at `Index`, or at the end when `Index` is `Count`.
    procedure Insert(Index: Integer; const S: string); virtual; abstract;
    procedure InsertObject(Index: Integer; const S: string; AObject: TObject); virtual;
    /// Replaces the strings by the lines of a file, in UTF-8 or in what a byte order mark at its
    /// start tells. Raises `EFOpenError` when it cannot be opened, and the strings stay.
    procedure LoadFromFile(const FileName: string); overload; virtual;
    /// Replaces the strings by the lines of a file in `Encoding`. The list keeps a copy of the
    /// encoding, so the caller may free it.
    procedure LoadFromFile(const FileName: string; Encoding: TEncoding); overload; virtual;
    /// Replaces the strings by the lines from the position of `Stream` to its end.
    procedure LoadFromStream(const Stream: TStream); overload; virtual;
    procedure LoadFromStream(const Stream: TStream; Encoding: TEncoding); overload; virtual;
    /// Takes a string with its object out and puts it at `NewIndex`.
    procedure Move(CurIndex, NewIndex: Integer); virtual;
    /// Writes `Text` to a file, replacing an existing one, in the encoding of the last load
    /// (`Encoding`) with its byte order mark if it has one, or else in UTF-8 without one.
    procedure SaveToFile(const FileName: string); overload; virtual;
    /// Writes `Text` to a file in `Encoding`, starting with its byte order mark: `TEncoding.UTF8`
    /// writes one.
    procedure SaveToFile(const FileName: string; Encoding: TEncoding); overload; virtual;
    /// Writes to the position of `Stream` what `SaveToFile` writes to a file.
    procedure SaveToStream(const Stream: TStream); overload; virtual;
    procedure SaveToStream(const Stream: TStream; Encoding: TEncoding); overload; virtual;
    /// A copy of the strings.
    function ToStringArray: TArray<string>;
    /// A copy of the references to the objects.
    function ToObjectArray: TArray<TObject>;
    /// The number of strings there is room for; the list makes more on its own.
    property Capacity: Integer read GetCapacity write SetCapacity;
    /// The strings as one line, as `DelimitedText` with `,` and `"` and without `StrictDelimiter`.
    /// Setting it splits at spaces too: `a b,c` is three strings.
    property CommaText: string read GetCommaText write SetCommaText;
    property Count: Integer read GetCount;
    /// What separates the strings in `DelimitedText`; `,` at first.
    property Delimiter: Char read FDelimiter write FDelimiter;
    /// The strings as one line with `Delimiter` between them. A string that has a delimiter, a
    /// quote or (without `StrictDelimiter`) a space is put in `QuoteChar`. Setting it replaces the
    /// strings; unless `StrictDelimiter` is set first, it splits at spaces too.
    property DelimitedText: string read GetDelimitedText write SetDelimitedText;
    /// The encoding of the last load, `nil` before one.
    property Encoding: TEncoding read FEncoding;
    /// What `Text` puts after each string; LF at first on every target. When it is changed, `Text`
    /// splits only at it.
    property LineBreak: string read FLineBreak write FLineBreak;
    /// The part of the string before `NameValueSeparator`; empty when it has none.
    property Names[Index: Integer]: string read GetName;
    /// What separates the name from the value in `Names` and `Values`; `=` at first.
    property NameValueSeparator: Char read FNameValueSeparator write FNameValueSeparator;
    /// The object kept with the string, `nil` if none. Setting it does not free the one that was
    /// there, not even with `OwnsObjects`.
    property Objects[Index: Integer]: TObject read GetObject write PutObject;
    /// What `DelimitedText` puts around strings; `"` at first.
    property QuoteChar: Char read FQuoteChar write FQuoteChar;
    /// Whether `DelimitedText` splits only at `Delimiter`, and not at spaces too; `False` at first.
    property StrictDelimiter: Boolean read FStrictDelimiter write FStrictDelimiter;
    property Strings[Index: Integer]: string read Get write Put; default;
    /// A slice as an array: `List[1..3]`, `List[1..]`. It is cut to the strings that exist, and
    /// does not raise outside them.
    property Strings[const Range: TIndexRange]: TArray<string> read GetRange; default;
    /// The strings with a line break after each, the last one too. Setting it replaces the strings
    /// by the lines (CR LF, LF or CR); a line break at the end starts no further line.
    property Text: string read GetTextStr write SetTextStr;
    /// The value of the first string `Name=Value` with that name, compared as `IndexOf` does; empty
    /// when there is none. Setting it changes that string or adds one; setting it to empty deletes
    /// the string. In a sorted list changing one that is there raises `EStringListError`.
    property Values[const Name: string]: string read GetValue write SetValue;
    /// The part of the string after `NameValueSeparator`; empty when it has none. Setting it to
    /// empty deletes the string.
    property ValueFromIndex[Index: Integer]: string read GetValueFromIndex write SetValueFromIndex;
  end;

  /// One string of a `TStringList` with its object.
  TStringItem = record
    FString: string;
    FObject: TObject;
  end;

  TStringList = class;

  /// The order for `CustomSort`: negative when the string at `Index1` comes before the one at
  /// `Index2`, 0 when they are equal. It must not change the list.
  TStringListSortCompare = function(List: TStringList; Index1, Index2: Integer): Integer;

  /// A list of strings, each with an object, that can keep itself sorted. Not reference counted:
  /// free it. Comparing ignores case unless `CaseSensitive`, and never depends on the locale.
  ///
  /// ```pascal
  /// uses System.Classes;
  ///
  /// var List := TStringList.Create;
  /// try
  ///   List.Text := 'pear'#10'apple';
  ///   List.Sort;
  ///   List.Values['color'] := 'red';
  ///   WriteLn(List.CommaText);     // => apple,pear,color=red
  ///   WriteLn(List.IndexOf('PEAR')); // => 1
  /// finally
  ///   List.Free;
  /// end;
  /// ```
  TStringList = class(TStrings)
  private
    FItems: TArray<TStringItem>;
    FCount: Integer;
    FSorted: Boolean;
    FDuplicates: TDuplicates;
    FCaseSensitive: Boolean;
    FOwnsObjects: Boolean;
    FOnChange: TNotifyEvent;
    FOnChanging: TNotifyEvent;
    procedure SetSorted(Value: Boolean);
    procedure SetCaseSensitive(Value: Boolean);
    procedure SetOwnsObjects(Value: Boolean);
    // Raises EInvalidOperation when AObject cannot be owned (OwnsObjects; TStringList.md 3.5).
    procedure CheckOwnable(AObject: TObject);
    procedure CheckIndex(Index, Max: Integer);
    procedure CheckUnsorted(const What: string);
    // The string at Index; ERangeError outside 0..Count - 1 (whatever Get does in a descendant).
    function GetString(Index: Integer): string;
    // Writes Item at Index; ERangeError outside 0..Count - 1.
    procedure SetItem(Index: Integer; const Item: TStringItem);
    // Puts Item in front of Index (0..Count), growing the array as TList<T> does.
    procedure InsertAt(Index: Integer; const Item: TStringItem);
    // Takes the line at Index (0..Count - 1) out.
    procedure RemoveAt(Index: Integer);
    // Whether the order of the list is the one CompareStrings has here (not overridden), which
    // Sort, Find and IndexOf then compare directly.
    function HasOwnOrder: Boolean;
    // Sorts with Compare whether or not the list is Sorted.
    procedure SortBy(Compare: TStringListSortCompare);
    // Frees Items[From..] in order; when one Free raises, the rest are still freed, and the
    // exceptions overlap.
    procedure FreeObjects(const Items: TArray<TStringItem>; From: Integer);
    procedure InsertItem(Index: Integer; const S: string; AObject: TObject);
  protected
    function Get(Index: Integer): string; override;
    function GetCount: Integer; override;
    function GetObject(Index: Integer): TObject; override;
    procedure Put(Index: Integer; const S: string); override;
    procedure PutObject(Index: Integer; AObject: TObject); override;
    function GetCapacity: Integer; override;
    procedure SetCapacity(NewCapacity: Integer); override;
    procedure SetUpdateState(Updating: Boolean); override;
    /// Calls `OnChanging`, except between `BeginUpdate` and `EndUpdate`.
    procedure Changing; virtual;
    /// Calls `OnChange`, except between `BeginUpdate` and `EndUpdate`.
    procedure Changed; virtual;
    /// As `CompareStr` when `CaseSensitive`, else as `AnsiCompareText`. Override it to give the
    /// list another order.
    function CompareStrings(const S1, S2: string): Integer; override;
  public
    constructor Create; overload;
    /// A list that frees its objects when `OwnsObjects`.
    constructor Create(OwnsObjects: Boolean); overload;
    destructor Destroy; override;
    /// Adds the string at the end, or where the order puts it when `Sorted`, and returns its index.
    /// For a string that a sorted list already has, see `Duplicates`.
    function Add(const S: string): Integer; override;
    function AddObject(const S: string; AObject: TObject): Integer; override;
    /// Removes all the strings, and frees their objects when `OwnsObjects`.
    procedure Clear; override;
    /// Removes the string at `Index`, and frees its object when `OwnsObjects`.
    procedure Delete(Index: Integer); override;
    procedure Exchange(Index1, Index2: Integer); override;
    /// Searches a list that is in order, in a time that grows only with the logarithm of its
    /// length. Returns `True` and the first index of the string, or `False` and the index where it
    /// belongs. In a list that is not in order the result means nothing: use `IndexOf`.
    function Find(const S: string; var Index: Integer): Boolean; virtual;
    function IndexOf(const S: string): Integer; override;
    /// Puts the string before the one at `Index`, or at the end when `Index` is `Count`. Raises
    /// `EStringListError` in a sorted list: use `Add`.
    procedure Insert(Index: Integer; const S: string); override;
    procedure InsertObject(Index: Integer; const S: string; AObject: TObject); override;
    procedure Move(CurIndex, NewIndex: Integer); override;
    /// Puts the strings in order once; equal ones keep their order. `Sorted` keeps the list in
    /// order.
    procedure Sort; virtual;
    /// Puts the strings in the order of `Compare` once; equal ones keep their order. Does nothing
    /// when `Sorted`.
    procedure CustomSort(Compare: TStringListSortCompare); virtual;
    /// What `Add` does in a sorted list with a string that is there already; `dupIgnore` at first.
    /// No effect in a list that is not `Sorted`.
    property Duplicates: TDuplicates read FDuplicates write FDuplicates;
    /// Whether the list keeps its strings in order. Setting it to `True` sorts them. While it is
    /// set, `Add` puts each string in its place, `IndexOf` is fast, and `Insert`, `Move`,
    /// `Exchange` and changing a string raise `EStringListError`.
    property Sorted: Boolean read FSorted write SetSorted;
    /// Whether comparing strings distinguishes case; `False` at first. Changing it sorts a sorted
    /// list again.
    property CaseSensitive: Boolean read FCaseSensitive write SetCaseSensitive;
    /// Whether the list frees an object when its string is removed and when the list is freed;
    /// `False` at first. Raises `EInvalidOperation` for objects of a reference counted class.
    property OwnsObjects: Boolean read FOwnsObjects write SetOwnsObjects;
    /// Called after each change, once for all between `BeginUpdate` and `EndUpdate`.
    property OnChange: TNotifyEvent read FOnChange write FOnChange;
    /// Called before each change, once for all between `BeginUpdate` and `EndUpdate`.
    property OnChanging: TNotifyEvent read FOnChanging write FOnChanging;
  end;
