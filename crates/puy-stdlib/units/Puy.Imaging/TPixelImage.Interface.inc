type
  // An image of Width by Height pixels. Assigning it shares the pixels (Clone copies them);
  // Default(TPixelImage) is the empty image
  TPixelImage = record
  private
    FWidth, FHeight: Integer;
    FPixels: TBytes;
    procedure CheckNotEmpty(const Method: string);
    function ResizeFor(
      const Method: string;
      Width, Height: Integer;
      Resampling: TResampling
    ): TPixelImage;
    function ColorStart(X, Y: Integer): Integer;
    function GetColor(X, Y: Integer): TRgbaColor;
    procedure SetColor(X, Y: Integer; const Value: TRgbaColor);
  public
    // Every pixel is transparent (all four bytes are 0)
    class function Create(Width, Height: Integer): TPixelImage; static;
    // Keeps the array itself, without copying it
    class function FromPixels(Width, Height: Integer; const Pixels: TBytes): TPixelImage; static;

    // ---- Reading and writing (ImageFiles, Png, JpegWrite) ----
    // Tells the format and the size without reading the pixels
    class function ReadInfo(const Data: TBytes): TImageInfo; static;
    // The format is told by the first bytes, not by the name of a file
    class function Decode(const Data: TBytes): TPixelImage; overload; static;
    class function Decode(const Data: TBytes; const Options: TImageReadOptions): TPixelImage;
        overload; static;
    class function LoadFromFile(const FileName: string): TPixelImage; overload; static;
    class function LoadFromFile(
      const FileName: string;
      const Options: TImageReadOptions
    ): TPixelImage; overload; static;
    // Reads from the position of the stream to its end
    class function LoadFromStream(Stream: TStream): TPixelImage; overload; static;
    class function LoadFromStream(
      Stream: TStream;
      const Options: TImageReadOptions
    ): TPixelImage; overload; static;
    function EncodePng(Compression: TPngCompression = TPngCompression.Fast): TBytes;
    function EncodeJpeg(Quality: Integer = 85): TBytes; overload;
    function EncodeJpeg(const Options: TJpegOptions): TBytes; overload;
    // The format follows the extension: .png, .jpg or .jpeg
    procedure SaveToFile(const FileName: string);
    procedure SaveToStream(Stream: TStream; Format: TImageFormat);

    // ---- Resizing (Resize): each returns a new image ----
    function Resize(
      Width, Height: Integer;
      Resampling: TResampling = TResampling.Linear
    ): TPixelImage;
    // The largest size within MaxWidth by MaxHeight that keeps the proportions. An image that
    // fits already keeps its size unless Enlarge is True
    function ResizeToFit(
      MaxWidth, MaxHeight: Integer;
      Resampling: TResampling = TResampling.Linear;
      Enlarge: Boolean = False
    ): TPixelImage;

    // ---- Moving the pixels: each returns a new image ----
    function Crop(X, Y, Width, Height: Integer): TPixelImage;
    // Clockwise
    function Rotate90: TPixelImage;
    function Rotate180: TPixelImage;
    function Rotate270: TPixelImage;
    // Left and right change places
    function FlipHorizontal: TPixelImage;
    // Top and bottom change places
    function FlipVertical: TPixelImage;

    // The same image with pixels of its own
    function Clone: TPixelImage;
    // The index in Pixels of the first byte of the row Y
    function RowStart(Y: Integer): Integer;

    property Width: Integer read FWidth;
    property Height: Integer read FHeight;
    // R, G, B and A of each pixel, row by row from the top, without padding
    property Pixels: TBytes read FPixels;
    property Colors[X, Y: Integer]: TRgbaColor read GetColor write SetColor;
  end;
