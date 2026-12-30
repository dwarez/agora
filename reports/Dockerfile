FROM node:24-slim
WORKDIR /app
COPY codes.json server.mjs ./
USER 1000
EXPOSE 7860
CMD ["node", "server.mjs"]
