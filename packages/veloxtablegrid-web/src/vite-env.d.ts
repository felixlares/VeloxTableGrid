declare module '*?worker&inline' {
  const workerConstructor: {
    new (): Worker;
  };
  export default workerConstructor;
}

declare const __VTG_VERSION__: string;
declare const __VTG_PACKAGE__: string;
