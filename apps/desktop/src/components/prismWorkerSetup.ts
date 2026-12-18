// Prism's default worker listener expects its own JSON protocol. Configure it
// before the side-effect imports register grammars in this worker.
Object.assign(self, { Prism: { disableWorkerMessageHandler: true } });
export {};
