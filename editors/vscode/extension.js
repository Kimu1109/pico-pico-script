// pico-pico-script の VS Code 拡張（DESIGN.md §5.1）：言語サーバー `pps lsp` を起動してつなぐ。
// 色付けは syntaxes/pico.tmLanguage.json（言語サーバーがなくても効く）。
'use strict';

const vscode = require('vscode');
const { LanguageClient } = require('vscode-languageclient/node');

let client;

function activate(context) {
    const command = vscode.workspace.getConfiguration('pps').get('path') || 'pps';
    const serverOptions = { command, args: ['lsp'] };
    const clientOptions = {
        documentSelector: [{ scheme: 'file', language: 'pico' }],
    };
    client = new LanguageClient('pps', 'pico-pico-script', serverOptions, clientOptions);
    client.start().catch((e) => {
        vscode.window.showWarningMessage(
            `pico-pico-script: cannot start the language server "${command} lsp" (${e.message}). ` +
                'Install pps (cargo install --path compiler) or set "pps.path".'
        );
    });
    context.subscriptions.push({ dispose: () => client && client.stop() });
}

function deactivate() {
    return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
