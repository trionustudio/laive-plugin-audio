cmake_minimum_required(VERSION 3.20)
project(LaiveAudioASIO LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

set(ASIO_SDK_DIR "" CACHE PATH "Caminho para o Steinberg ASIO SDK")

if(NOT ASIO_SDK_DIR)
    message(STATUS "Defina -DASIO_SDK_DIR=<caminho> para compilar LaiveAudioASIO.dll")
endif()

include_directories(
    ${CMAKE_CURRENT_SOURCE_DIR}/../shared
)
