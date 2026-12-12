type
  TJSONArray = class(TJSONValue)
  public
    type
      TEnumerator = record
      private
        FArray: TJSONArray;
        FIndex: Integer;
        function GetCurrent: TJSONValue;
      public
        function MoveNext: Boolean;
        property Current: TJSONValue read GetCurrent;
      end;
  private
    // The elements are FItems[0..FCount - 1] (a dynamic array, not a TList: releasing a tree
    // then costs no notification per element)
    FItems: TArray<TJSONValue>;
    FCount: Integer;
    procedure Append(const Element: TJSONValue);
    function GetCount: Integer;
    function GetItem(Index: Integer): TJSONValue;
  public
    constructor Create; overload;
    constructor Create(const Element: TJSONValue); overload;
    constructor Create(const Element1, Element2: TJSONValue); overload;
    function Add(const Element: string): TJSONArray; overload;
    function Add(Element: Int64): TJSONArray; overload;
    function Add(Element: Double): TJSONArray; overload;
    function Add(Element: Boolean): TJSONArray; overload;
    function Add(const Element: TJSONValue): TJSONArray; overload;
    function AddElement(const Element: TJSONValue): TJSONArray;
    function Remove(Index: Integer): TJSONValue;
    function GetEnumerator: TEnumerator;
    property Count: Integer read GetCount;
    property Items[Index: Integer]: TJSONValue read GetItem; default;
  end;
