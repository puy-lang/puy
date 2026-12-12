type
  TNetEncoding = class abstract
  private
    class var
      FBase64: TNetEncoding;
    class var
      FBase64URL: TNetEncoding;
    class var
      FURL: TNetEncoding;
    class var
      FHTML: TNetEncoding;
    class function GetBase64: TNetEncoding; static;
    class function GetBase64URL: TNetEncoding; static;
    class function GetURL: TNetEncoding; static;
    class function GetHTML: TNetEncoding; static;
    class procedure FreeStandard; static;
  protected
    function EncodeBytes(const Input: TBytes): TBytes; virtual; abstract;
    function DecodeBytes(const Input: TBytes): TBytes; virtual; abstract;
  public
    class property Base64: TNetEncoding read GetBase64;
    class property Base64URL: TNetEncoding read GetBase64URL;
    class property URL: TNetEncoding read GetURL;
    class property HTML: TNetEncoding read GetHTML;
    function Encode(const Input: string): string; overload;
    function Decode(const Input: string): string; overload;
    function EncodeBytesToString(const Input: TBytes): string;
    function DecodeStringToBytes(const Input: string): TBytes;
    function Encode(const Input: TBytes): TBytes; overload;
    function Decode(const Input: TBytes): TBytes; overload;
    function Encode(Input, Output: TStream): Integer; overload;
    function Decode(Input, Output: TStream): Integer; overload;
  end;
